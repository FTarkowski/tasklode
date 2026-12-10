//! `tasklode serve`: the board API and the embedded web UI on localhost.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{Path, Request, State};
use axum::http::{Method, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch};
use rust_embed::Embed;
use tasklode_core::{BoardDef, Config, SettingsError, StatusPatch};
use tokio::sync::Mutex;

#[derive(Embed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct Assets;

#[derive(Clone)]
struct App {
    root: Arc<PathBuf>,
    port: u16,
    /// One write at a time: every change re-reads the file it edits.
    writer: Arc<Mutex<()>>,
}

/// Serve the repository at `root` on `127.0.0.1:port` until the process stops.
pub async fn serve(root: PathBuf, port: u16) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port))).await?;
    let port = listener.local_addr()?.port();
    println!("Tasklode: http://127.0.0.1:{port}/");
    axum::serve(listener, router(root, port)).await
}

fn router(root: PathBuf, port: u16) -> Router {
    let app = App {
        root: Arc::new(root),
        port,
        writer: Arc::default(),
    };
    Router::new()
        .route("/api/boards", get(boards))
        .route("/api/boards/{id}", get(board))
        .route("/api/statuses/{id}", patch(update_status))
        .fallback(asset)
        .layer(middleware::from_fn_with_state(app.clone(), local_host_only))
        .with_state(app)
}

/// Refuse requests whose `Host` is not this server, so a web page cannot reach
/// the API through a DNS name pointed at 127.0.0.1 (DNS rebinding). Changes
/// also need an `Origin` of this server, so other sites cannot send them.
async fn local_host_only(State(app): State<App>, req: Request, next: Next) -> Response {
    if let Err(refused) = check_origin(&req, app.port) {
        return (StatusCode::FORBIDDEN, refused).into_response();
    }
    next.run(req).await
}

fn check_origin(req: &Request, port: u16) -> Result<(), &'static str> {
    let header = |name| req.headers().get(name).and_then(|h| h.to_str().ok());
    let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if !header(header::HOST).is_some_and(|h| hosts.iter().any(|a| a == h)) {
        return Err("unexpected Host header");
    }
    let reads = [Method::GET, Method::HEAD].contains(req.method());
    let origin_ok = header(header::ORIGIN)
        .and_then(|o| o.strip_prefix("http://"))
        .is_some_and(|o| hosts.iter().any(|a| a == o));
    if !reads && !origin_ok {
        return Err("changes must come from the Tasklode page");
    }
    Ok(())
}

// Config is read on every request, so edits on disk show up after a reload.
fn config(app: &App) -> Result<Config, Response> {
    Config::load(&app.root).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e).into_response())
}

async fn boards(State(app): State<App>) -> Result<Json<Vec<BoardDef>>, Response> {
    Ok(Json(config(&app)?.boards))
}

async fn board(State(app): State<App>, Path(id): Path<String>) -> Result<Response, Response> {
    let board = config(&app)?.load_board(&app.root, &id);
    Ok(match board {
        Some(board) => Json(board).into_response(),
        None => (StatusCode::NOT_FOUND, format!("no board `{id}`")).into_response(),
    })
}

// Json requires `Content-Type: application/json`, which plain HTML forms cannot send.
async fn update_status(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(patch): Json<StatusPatch>,
) -> Response {
    let _guard = app.writer.lock().await;
    let Err(e) = Config::update_status(&app.root, &id, &patch) else {
        return StatusCode::NO_CONTENT.into_response();
    };
    let status = match e {
        SettingsError::Invalid(_) => StatusCode::BAD_REQUEST,
        SettingsError::Conflict => StatusCode::CONFLICT,
        SettingsError::File(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, e.to_string()).into_response()
}

async fn asset(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let Some((file, path)) = Assets::get(path)
        .map(|f| (f, path))
        .or_else(|| Assets::get("index.html").map(|f| (f, "index.html")))
    else {
        return (
            StatusCode::NOT_FOUND,
            "web UI not built: run `npm run build` in web/",
        )
            .into_response();
    };
    let mime = match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    };
    ([(header::CONTENT_TYPE, mime)], file.data).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use tower::ServiceExt;

    async fn get(path: &str, host: &str) -> (StatusCode, String) {
        let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/demo"));
        let req = Request::get(path)
            .header(header::HOST, host)
            .body(Body::empty())
            .unwrap();
        let res = router(root, 4280).oneshot(req).await.unwrap();
        let status = res.status();
        let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn serves_boards_as_json() {
        let (status, body) = get("/api/boards", "127.0.0.1:4280").await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::OK, r#"[{"id":"main"}]"#)
        );
        let (status, body) = get("/api/boards/main", "localhost:4280").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains(r#""id":"TL-2""#) && body.contains(r#""invalid":[{"#));
        assert_eq!(
            get("/api/boards/x", "127.0.0.1:4280").await.0,
            StatusCode::NOT_FOUND
        );
    }

    async fn send(root: PathBuf, req: Request) -> StatusCode {
        router(root, 4280).oneshot(req).await.unwrap().status()
    }

    fn patch(origin: Option<&str>, content_type: &str, body: &str) -> Request {
        let mut req = Request::patch("/api/statuses/todo")
            .header(header::HOST, "127.0.0.1:4280")
            .header(header::CONTENT_TYPE, content_type);
        if let Some(origin) = origin {
            req = req.header(header::ORIGIN, origin);
        }
        req.body(Body::from(body.to_owned())).unwrap()
    }

    #[tokio::test]
    async fn changes_need_own_origin_and_json() {
        let dir = std::env::temp_dir().join(format!("tasklode-server-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".tasklode")).unwrap();
        let config = dir.join(".tasklode/config.yml");
        std::fs::write(&config, "statuses: [todo, done]\nboards: []\n").unwrap();
        let json = "application/json";
        let body = r#"{"name": "To do", "color": "blue"}"#;

        for (origin, content_type, expected) in [
            (None, json, StatusCode::FORBIDDEN),
            (Some("http://evil.example"), json, StatusCode::FORBIDDEN),
            (
                Some("http://127.0.0.1:4280"),
                "text/plain",
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
            ),
        ] {
            assert_eq!(
                send(dir.clone(), patch(origin, content_type, body)).await,
                expected
            );
        }
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            "statuses: [todo, done]\nboards: []\n"
        );

        let ok = patch(Some("http://localhost:4280"), json, body);
        assert_eq!(send(dir.clone(), ok).await, StatusCode::NO_CONTENT);
        assert!(
            std::fs::read_to_string(&config)
                .unwrap()
                .contains("name: \"To do\"")
        );
        let bad = patch(Some("http://localhost:4280"), json, r#"{"color": "teal"}"#);
        assert_eq!(send(dir.clone(), bad).await, StatusCode::BAD_REQUEST);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn rejects_foreign_host() {
        assert_eq!(
            get("/api/boards", "evil.example:4280").await.0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            get("/api/boards", "127.0.0.1:9999").await.0,
            StatusCode::FORBIDDEN
        );
    }
}

//! `tasklode serve`: the board API and the embedded web UI on localhost.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{Path, Request, State};
use axum::http::{StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use rust_embed::Embed;
use tasklode_core::{BoardDef, Config};

#[derive(Embed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct Assets;

#[derive(Clone)]
struct App {
    root: Arc<PathBuf>,
    port: u16,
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
    };
    Router::new()
        .route("/api/boards", get(boards))
        .route("/api/boards/{id}", get(board))
        .fallback(asset)
        .layer(middleware::from_fn_with_state(app.clone(), local_host_only))
        .with_state(app)
}

/// Refuse requests whose `Host` is not this server, so a web page cannot reach
/// the API through a DNS name pointed at 127.0.0.1 (DNS rebinding).
async fn local_host_only(State(app): State<App>, req: Request, next: Next) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok());
    let allowed = [
        format!("127.0.0.1:{}", app.port),
        format!("localhost:{}", app.port),
    ];
    if host.is_some_and(|h| allowed.iter().any(|a| a == h)) {
        next.run(req).await
    } else {
        (StatusCode::FORBIDDEN, "unexpected Host header").into_response()
    }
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

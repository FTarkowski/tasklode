//! `tasklode serve`: the board API and the embedded web UI on localhost.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Request, State};
use axum::http::{Method, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use rust_embed::Embed;
use serde::Deserialize;
use tasklode_core::{
    BoardDef, Config, Direction, NewStatus, NewTask, StatusPatch, TaskPatch, WriteError,
};
use tokio::sync::Mutex;

#[derive(Embed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct Assets;

#[derive(Clone)]
struct App {
    root: Arc<PathBuf>,
    port: u16,
    /// `--read-only`: every change is refused.
    read_only: bool,
    /// One write at a time: every change re-reads the file it edits.
    writer: Arc<Mutex<()>>,
}

/// Serve the repository at `root` on `127.0.0.1:port` until the process stops.
pub async fn serve(root: PathBuf, port: u16, read_only: bool) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port))).await?;
    let port = listener.local_addr()?.port();
    let mode = if read_only { " (read-only)" } else { "" };
    println!("Tasklode: http://127.0.0.1:{port}/{mode}");
    axum::serve(listener, router(root, port, read_only)).await
}

fn router(root: PathBuf, port: u16, read_only: bool) -> Router {
    let app = App {
        root: Arc::new(root),
        port,
        read_only,
        writer: Arc::default(),
    };
    Router::new()
        .route("/api/boards", get(boards))
        .route("/api/boards/{id}", get(board))
        .route("/api/boards/{id}/tasks", post(create_task))
        .route(
            "/api/boards/{board}/tasks/{id}",
            get(task_details).patch(edit_task),
        )
        .route(
            "/api/boards/{id}/columns/{status}/archive",
            post(archive_column),
        )
        .route("/api/statuses", post(add_status))
        .route(
            "/api/statuses/{id}",
            patch(update_status).delete(delete_status),
        )
        .route("/api/statuses/{id}/move", post(move_status))
        .route("/api/boards/{id}/move", post(move_card))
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
    if app.read_only && ![Method::GET, Method::HEAD].contains(req.method()) {
        return (
            StatusCode::FORBIDDEN,
            "the board is read-only (tasklode serve --read-only)",
        )
            .into_response();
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
        Some(board) => {
            let mut json = serde_json::to_value(board).expect("board serializes");
            json["read_only"] = app.read_only.into();
            Json(json).into_response()
        }
        None => (StatusCode::NOT_FOUND, format!("no board `{id}`")).into_response(),
    })
}

// Handlers that change files hold the writer lock and re-read what they edit.
// Json bodies require `Content-Type: application/json`, which plain HTML forms
// cannot send; `archive_column` has no body, so the Origin check guards it.

fn written(result: Result<impl IntoResponse, WriteError>, ok: StatusCode) -> Response {
    let e = match result {
        Ok(body) => return (ok, body).into_response(),
        Err(e) => e,
    };
    let status = match e {
        WriteError::NotFound(_) => StatusCode::NOT_FOUND,
        WriteError::Invalid(_) => StatusCode::BAD_REQUEST,
        WriteError::Refused(_) | WriteError::Conflict => StatusCode::CONFLICT,
        WriteError::File(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, e.to_string()).into_response()
}

async fn update_status(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(patch): Json<StatusPatch>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::update_status(&app.root, &id, &patch),
        StatusCode::NO_CONTENT,
    )
}

async fn add_status(State(app): State<App>, Json(new): Json<NewStatus>) -> Response {
    let _guard = app.writer.lock().await;
    written(Config::add_status(&app.root, &new), StatusCode::CREATED)
}

async fn delete_status(State(app): State<App>, Path(id): Path<String>) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::delete_status(&app.root, &id),
        StatusCode::NO_CONTENT,
    )
}

#[derive(Deserialize)]
struct Move {
    direction: Direction,
}

async fn move_status(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(m): Json<Move>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::move_status(&app.root, &id, m.direction),
        StatusCode::NO_CONTENT,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveCard {
    id: String,
    status: String,
    /// Card the moved one goes in front of; `null` puts it at the end.
    before: Option<String>,
}

async fn move_card(
    State(app): State<App>,
    Path(board): Path<String>,
    Json(m): Json<MoveCard>,
) -> Response {
    let _guard = app.writer.lock().await;
    let result = config(&app).map_err(|_| WriteError::File("cannot read config.yml".into()));
    let result =
        result.and_then(|c| c.move_card(&app.root, &board, &m.id, &m.status, m.before.as_deref()));
    written(result, StatusCode::NO_CONTENT)
}

async fn create_task(
    State(app): State<App>,
    Path(board): Path<String>,
    Json(task): Json<NewTask>,
) -> Response {
    let _guard = app.writer.lock().await;
    let result = config(&app).map_err(|_| WriteError::File("cannot read config.yml".into()));
    let result = result
        .and_then(|c| c.create_task(&app.root, &board, &task))
        .map(Json);
    written(result, StatusCode::CREATED)
}

async fn task_details(
    State(app): State<App>,
    Path((board, id)): Path<(String, String)>,
) -> Result<Response, Response> {
    let result = config(&app)?.task_details(&app.root, &board, &id).map(Json);
    Ok(written(result, StatusCode::OK))
}

async fn edit_task(
    State(app): State<App>,
    Path((board, id)): Path<(String, String)>,
    patch: Result<Json<TaskPatch>, JsonRejection>,
) -> Result<Response, Response> {
    let Json(patch) = patch.map_err(|e| match e {
        JsonRejection::JsonDataError(_) => (StatusCode::BAD_REQUEST, e.body_text()).into_response(),
        _ => e.into_response(),
    })?;
    let _guard = app.writer.lock().await;
    let result = config(&app)?.edit_task(&app.root, &board, &id, &patch);
    if matches!(result, Err(WriteError::Conflict)) {
        return Ok((StatusCode::CONFLICT, "the task changed on disk; reload it").into_response());
    }
    Ok(written(result.map(Json), StatusCode::OK))
}

async fn archive_column(
    State(app): State<App>,
    Path((board, status)): Path<(String, String)>,
) -> Response {
    let _guard = app.writer.lock().await;
    let result = config(&app).map_err(|_| WriteError::File("cannot read config.yml".into()));
    let result = result
        .and_then(|c| c.archive_column(&app.root, &board, &status))
        .map(|archived| Json(serde_json::json!({ "archived": archived })));
    written(result, StatusCode::OK)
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
        let res = router(root, 4280, false).oneshot(req).await.unwrap();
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
        router(root, 4280, false)
            .oneshot(req)
            .await
            .unwrap()
            .status()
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
                .contains("name: To do\n")
        );
        let bad = patch(Some("http://localhost:4280"), json, r#"{"color": "teal"}"#);
        assert_eq!(send(dir.clone(), bad).await, StatusCode::BAD_REQUEST);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn write(method: Method, path: &str, body: &str) -> Request {
        Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "127.0.0.1:4280")
            .header(header::ORIGIN, "http://127.0.0.1:4280")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap()
    }

    #[tokio::test]
    async fn creates_archives_and_guards_columns() {
        let dir = std::env::temp_dir().join(format!("tasklode-server-ops-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".tasklode/b")).unwrap();
        std::fs::write(
            dir.join(".tasklode/config.yml"),
            "statuses: [todo, done]\nboards:\n  - id: main\n    path: .tasklode/b\n",
        )
        .unwrap();
        let create = write(
            Method::POST,
            "/api/boards/main/tasks",
            r#"{"title": "First", "status": "todo"}"#,
        );
        let res = router(dir.clone(), 4280, false)
            .oneshot(create)
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
        let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        assert_eq!(
            &body[..],
            br#"{"id":"TL-1","path":".tasklode/b/TL-1-first.md"}"#
        );

        let delete = write(Method::DELETE, "/api/statuses/todo", "");
        assert_eq!(send(dir.clone(), delete).await, StatusCode::CONFLICT);
        let archive = write(Method::POST, "/api/boards/main/columns/todo/archive", "");
        assert_eq!(send(dir.clone(), archive).await, StatusCode::OK);
        let delete = write(Method::DELETE, "/api/statuses/todo", "");
        // Archived tasks still use the status.
        assert_eq!(send(dir.clone(), delete).await, StatusCode::CONFLICT);
        let add = write(Method::POST, "/api/statuses", r#"{"id": "review"}"#);
        assert_eq!(send(dir.clone(), add).await, StatusCode::CREATED);
        let mv = write(
            Method::POST,
            "/api/statuses/review/move",
            r#"{"direction": "left"}"#,
        );
        assert_eq!(send(dir.clone(), mv).await, StatusCode::NO_CONTENT);
        let config = std::fs::read_to_string(dir.join(".tasklode/config.yml")).unwrap();
        assert!(config.starts_with("statuses:\n  - todo\n  - review\n  - done\n"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn edits_task_details_and_refuses_stale_or_invalid_requests() {
        let dir =
            std::env::temp_dir().join(format!("tasklode-server-detail-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".tasklode/b")).unwrap();
        std::fs::write(
            dir.join(".tasklode/config.yml"),
            "statuses: [todo, done]\npriorities: [high]\nboards:\n  - id: main\n    path: .tasklode/b\n",
        ).unwrap();
        let file = dir.join(".tasklode/b/TL-1-first.md");
        let text = "---\ntype: task\nid: TL-1\ntitle: First\ntask_status: todo\ncreated: 2026-12-10\n---\n\nOld Markdown\n";
        std::fs::write(&file, text).unwrap();
        std::fs::write(
            dir.join(".tasklode/b/TL-2-archived.md"),
            text.replace("TL-1", "TL-2")
                .replace("created:", "archived: true\ncreated:"),
        )
        .unwrap();
        let app = router(dir.clone(), 4280, false);
        let path = "/api/boards/main/tasks/TL-1";

        for id in ["TL-2", "TL-404"] {
            let req = write(Method::GET, &format!("/api/boards/main/tasks/{id}"), "");
            assert_eq!(
                app.clone().oneshot(req).await.unwrap().status(),
                StatusCode::NOT_FOUND
            );
        }

        let res = app
            .clone()
            .oneshot(write(Method::GET, path, ""))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        let details: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(details["id"], "TL-1");
        assert_eq!(details["body"], "\nOld Markdown\n");
        assert_eq!(details["created"], "2026-12-10");
        assert!(details["updated"].is_null());
        let version = details["version"].as_str().unwrap();
        assert_eq!(version.len(), 16);

        for fields in [
            serde_json::json!({ "priority": "unknown" }),
            serde_json::json!({ "assignees": ["@unknown"] }),
            serde_json::json!({ "title": "Never written", "status": "unknown" }),
            serde_json::json!({ "title": null }),
            serde_json::json!({ "tags": ["first\nsecond"] }),
        ] {
            let payload = serde_json::json!({ "version": version, "fields": fields }).to_string();
            assert_eq!(
                app.clone()
                    .oneshot(write(Method::PATCH, path, &payload))
                    .await
                    .unwrap()
                    .status(),
                StatusCode::BAD_REQUEST
            );
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        }

        let external = text.replace("Old Markdown", "External edit");
        std::fs::write(&file, &external).unwrap();
        let payload = serde_json::json!({ "version": version, "body": "Panel edit" }).to_string();
        let res = app
            .clone()
            .oneshot(write(Method::PATCH, path, &payload))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CONFLICT);
        assert_eq!(
            &to_bytes(res.into_body(), usize::MAX).await.unwrap()[..],
            b"the task changed on disk; reload it"
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), external);

        let details = Config::load(&dir)
            .unwrap()
            .task_details(&dir, "main", "TL-1")
            .unwrap();
        let payload = serde_json::json!({
            "version": details.version,
            "fields": { "title": "Renamed", "priority": "high" },
            "body": "Panel edit"
        })
        .to_string();
        let res = app
            .clone()
            .oneshot(write(Method::PATCH, path, &payload))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        let after: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(after["title"], "Renamed");
        assert_eq!(after["priority"], "high");
        assert_eq!(after["body"], "Panel edit");
        assert_eq!(after["path"], ".tasklode/b/TL-1-first.md");
        assert_ne!(after["version"], details.version);
        let res = app.oneshot(write(Method::GET, path, "")).await.unwrap();
        assert_eq!(to_bytes(res.into_body(), usize::MAX).await.unwrap(), body);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn read_only_refuses_changes() {
        let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/demo"));
        let req = write(Method::POST, "/api/statuses", r#"{"id": "x"}"#);
        let res = router(root.clone(), 4280, true).oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
        let path = "/api/boards/main/tasks/TL-3";
        let req = write(Method::GET, path, "");
        assert_eq!(
            router(root.clone(), 4280, true)
                .oneshot(req)
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
        let req = write(
            Method::PATCH,
            path,
            r#"{"version":"0000000000000000","fields":{"title":"First"}}"#,
        );
        assert_eq!(
            router(root.clone(), 4280, true)
                .oneshot(req)
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        let req = Request::get("/api/boards/main")
            .header(header::HOST, "127.0.0.1:4280")
            .body(Body::empty())
            .unwrap();
        let body = to_bytes(
            router(root, 4280, true)
                .oneshot(req)
                .await
                .unwrap()
                .into_body(),
            usize::MAX,
        )
        .await
        .unwrap();
        assert!(String::from_utf8_lossy(&body).contains(r#""read_only":true"#));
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

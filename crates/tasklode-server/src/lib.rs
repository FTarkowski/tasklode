//! `tasklode serve`: the board API and the embedded web UI on localhost.

mod git;
mod profile;
mod renumber;
mod routing;
mod settings;
mod users;

use std::net::SocketAddr;
use std::path::{Path as FsPath, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, Query, Request};
use axum::http::{HeaderName, HeaderValue, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post, put};
use rust_embed::Embed;
use serde::{Deserialize, Serialize};
use tasklode_core::{
    BoardDef, Card, CardPosition, Config, Created, Direction, NewNote, NewStatus, NewTask,
    StatusPatch, TaskPatch, WriteError,
};
use tokio::sync::Mutex;

pub use crate::routing::Repositories;

#[derive(Embed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct Assets;

// dnd-kit inserts a style element for drag behavior, so styles allow inline CSS.
const CONTENT_SECURITY_POLICY: &str = concat!(
    "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; ",
    "img-src 'self' data: https://github.com https://avatars.githubusercontent.com; ",
    "connect-src 'self'; font-src 'self'; object-src 'none'; ",
    "base-uri 'none'; form-action 'self'; frame-ancestors 'none'"
);

#[derive(Clone)]
struct App {
    root: Arc<PathBuf>,
    /// `--read-only`: every change is refused.
    read_only: bool,
    /// One write at a time: every change re-reads the file it edits.
    writer: Arc<Mutex<()>>,
    repairs: Arc<renumber::Repairs>,
}

/// Serve local repositories on `127.0.0.1:port` until the process stops.
pub async fn serve(
    repos: Repositories,
    port: u16,
    read_only: bool,
    on_listen: impl FnOnce(u16) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port))).await?;
    let port = listener.local_addr()?.port();
    on_listen(port)?;
    let access = routing::Access::new(repos, port, read_only);
    let server = axum::serve(listener, repository_router(access.clone()));
    if read_only {
        return server.await;
    }
    tokio::select! {
        result = async { server.await } => result,
        () = access.repairs.watch(&access.repos, &access.writer) => unreachable!(),
    }
}

#[cfg(test)]
fn router(root: PathBuf, port: u16, read_only: bool) -> Router {
    repository_router(routing::Access::new(
        Repositories::Single(Arc::new(root)),
        port,
        read_only,
    ))
}

fn repository_router(access: routing::Access) -> Router {
    Router::new()
        .route("/api/me", get(profile::me))
        .route(
            "/api/me/preferences",
            get(profile::preferences).put(profile::save),
        )
        .route("/api/about", get(about))
        .route("/api/changes", get(changes))
        .route("/api/git", get(git_status))
        .route("/api/git/repositories", get(git_repositories))
        .route("/api/git/commit", post(git_commit))
        .route("/api/boards", get(boards))
        .route("/api/boards/{id}", get(board))
        .route("/api/boards/{id}/archived", get(archived_cards))
        .route("/api/boards/{id}/tasks", post(create_task))
        .route(
            "/api/boards/{board}/tasks/{id}",
            get(task_details).patch(edit_task),
        )
        .route("/api/boards/{board}/tasks/{id}/links", patch(change_links))
        .route("/api/boards/{board}/tasks/{id}/copy", post(copy_task))
        .route("/api/boards/{board}/tasks/{id}/notes", post(add_note))
        .route("/api/boards/{board}/tasks/{id}/archive", post(archive_task))
        .route("/api/boards/{board}/tasks/{id}/restore", post(restore_task))
        .route("/api/boards/{board}/tasks/{id}/open", post(open_task))
        .route(
            "/api/boards/{id}/columns/{status}/archive",
            post(archive_column),
        )
        .route("/api/areas", post(add_area).patch(change_area))
        .route("/api/users", get(users::list).post(users::add))
        .route(
            "/api/users/import",
            get(users::import_plan).post(users::import),
        )
        .route(
            "/api/users/{id}",
            patch(users::update).delete(users::remove),
        )
        .route(
            "/api/priorities",
            post(settings::add_priority)
                .patch(settings::rename_priority)
                .delete(settings::remove_priority),
        )
        .route("/api/priorities/move", post(settings::move_priority))
        .route("/api/settings/name", patch(settings::set_project_name))
        .route("/api/settings/id-prefix", patch(settings::set_id_prefix))
        .route("/api/settings/agent-queue", put(settings::set_agent_queue))
        .route(
            "/api/settings/board-override",
            put(settings::set_board_override),
        )
        .route(
            "/api/settings/boards",
            get(settings::boards)
                .post(settings::add_board)
                .patch(settings::update_board)
                .delete(settings::remove_board),
        )
        .route("/api/settings/board-import", post(settings::import_board))
        .route("/api/statuses", post(add_status))
        .route(
            "/api/statuses/{id}",
            patch(update_status).delete(delete_status),
        )
        .route("/api/statuses/{id}/move", post(move_status))
        .route("/api/boards/{id}/move", post(move_card))
        .fallback(asset)
        .layer(middleware::from_fn_with_state(
            access,
            routing::local_host_only,
        ))
        .layer(middleware::from_fn(security_headers))
}

async fn security_headers(req: Request, next: Next) -> Response {
    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        (HeaderName::from_static("x-dns-prefetch-control"), "off"),
        (header::X_FRAME_OPTIONS, "DENY"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

// Config is read on every request, so edits on disk show up after a reload.
fn config(app: &App) -> Result<Config, Response> {
    Config::load(&app.root).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e).into_response())
}

#[derive(Serialize)]
struct BoardList {
    project_name: Option<String>,
    configured_name: Option<String>,
    folder_name: Option<String>,
    read_only: bool,
    boards: Vec<BoardOption>,
}

#[derive(Serialize)]
struct BoardOption {
    #[serde(flatten)]
    board: BoardDef,
    open_count: usize,
}

async fn boards(Extension(app): Extension<App>) -> Result<Json<BoardList>, Response> {
    let config = config(&app)?;
    tokio::task::spawn_blocking(move || {
        let boards = config
            .boards
            .iter()
            .map(|board| BoardOption {
                open_count: config.open_task_count(&app.root, board),
                board: board.clone(),
            })
            .collect();
        Json(BoardList {
            project_name: git::project_name(&app.root, config.name.clone()),
            configured_name: config.name,
            folder_name: git::project_folder(&app.root),
            read_only: app.read_only,
            boards,
        })
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
}

#[derive(Deserialize)]
struct Changes {
    since: Option<String>,
}

async fn changes(
    Extension(app): Extension<App>,
    Query(query): Query<Changes>,
) -> Result<Response, Response> {
    let scan = || scan_board(&app);
    let (initial, notices) = scan().await?;
    let (fingerprint, notices) = if query.since.as_deref() == Some(&initial) {
        let wait = async {
            loop {
                tokio::time::sleep(renumber::INTERVAL).await;
                let (latest, notices) = scan().await?;
                if latest != initial {
                    return Ok((latest, notices));
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(25), wait)
            .await
            .unwrap_or(Ok((initial, notices)))?
    } else {
        (initial, notices)
    };
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({ "fingerprint": fingerprint, "renumbered": notices })),
    )
        .into_response())
}

async fn scan_board(app: &App) -> Result<(String, Vec<tasklode_core::Renumbered>), Response> {
    let result = app
        .repairs
        .scan(&app.root, &app.writer, app.read_only)
        .await;
    result.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
}

async fn board(
    Extension(app): Extension<App>,
    Path(id): Path<String>,
) -> Result<Response, Response> {
    if !app.read_only {
        scan_board(&app).await?;
    }
    board_response(app, id, false).await
}

#[derive(Serialize)]
struct DatedCard {
    #[serde(flatten)]
    card: Card,
    created: String,
}

#[derive(Serialize)]
struct BoardResponse {
    #[serde(flatten)]
    board: tasklode_core::Board<DatedCard>,
    read_only: bool,
}

async fn archived_cards(
    Extension(app): Extension<App>,
    Path(id): Path<String>,
) -> Result<Response, Response> {
    board_response(app, id, true).await
}

async fn board_response(app: App, id: String, archived: bool) -> Result<Response, Response> {
    let warnings = app.repairs.warnings(&app.root).await;
    tokio::task::spawn_blocking(move || {
        let mut board = config(&app)?
            .load_board_as(&app.root, &id, archived, |mut card| DatedCard {
                created: std::mem::take(&mut card.created),
                card,
            })
            .ok_or_else(|| (StatusCode::NOT_FOUND, format!("no board `{id}`")).into_response())?;
        board.link_problems.extend(warnings);
        Ok(if archived {
            Json(board.cards).into_response()
        } else {
            Json(BoardResponse {
                read_only: app.read_only || board.locked,
                board,
            })
            .into_response()
        })
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())?
}

// Handlers that change files hold the writer lock and re-read what they edit.
// Json bodies require `Content-Type: application/json`, which plain HTML forms
// cannot send. POST requests without a body are guarded by the Origin check.

fn written(result: Result<impl IntoResponse, WriteError>, ok: StatusCode) -> Response {
    let e = match result {
        Ok(body) => return (ok, body).into_response(),
        Err(e) => e,
    };
    let status = match e {
        WriteError::NotFound(_) => StatusCode::NOT_FOUND,
        WriteError::Invalid(_) => StatusCode::BAD_REQUEST,
        WriteError::Refused(_) | WriteError::Conflict(_) | WriteError::ClaimConflict(_) => {
            StatusCode::CONFLICT
        }
        WriteError::File(_) | WriteError::Busy(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, e.to_string()).into_response()
}

async fn about(Extension(app): Extension<App>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "path": app.root.canonicalize().unwrap_or_else(|_| app.root.as_ref().clone()).display().to_string(),
        "read_only": app.read_only,
    }))
}

#[derive(Deserialize)]
struct Actor {
    #[serde(rename = "as")]
    id: Option<String>,
}

fn task_config(app: &App, actor: &Actor) -> Result<Config, WriteError> {
    Config::load(&app.root)
        .map_err(WriteError::File)?
        .with_actor(&app.root, actor.id.as_deref())
}

async fn git_status(
    Extension(app): Extension<App>,
    Query(target): Query<git::Target>,
) -> Result<Response, Response> {
    let result = tokio::task::spawn_blocking(move || git::status(&app.root, &target))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())?;
    Ok(written(result.map(Json), StatusCode::OK))
}

async fn git_repositories(Extension(app): Extension<App>) -> Result<Response, Response> {
    let result = tokio::task::spawn_blocking(move || git::repository_statuses(&app.root))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())?;
    Ok(written(result.map(Json), StatusCode::OK))
}

async fn git_commit(
    Extension(app): Extension<App>,
    Query(target): Query<git::Target>,
    Json(commit): Json<git::CommitRequest>,
) -> Result<Response, Response> {
    let guard = app.writer.lock_owned().await;
    let result = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        git::commit(&app.root, &target, commit)
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())?;
    Ok(written(result, StatusCode::NO_CONTENT))
}

#[derive(Deserialize)]
struct SettingsScope {
    board: Option<String>,
}

async fn update_status(
    Extension(app): Extension<App>,
    Query(scope): Query<SettingsScope>,
    Path(id): Path<String>,
    Json(patch): Json<StatusPatch>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::update_status(&app.root, scope.board.as_deref(), &id, &patch),
        StatusCode::NO_CONTENT,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewArea {
    name: String,
}

async fn add_area(
    Extension(app): Extension<App>,
    Query(scope): Query<SettingsScope>,
    Json(new): Json<NewArea>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::add_area(&app.root, scope.board.as_deref(), &new.name).map(Json),
        StatusCode::CREATED,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AreaChange {
    name: String,
    #[serde(deserialize_with = "required_area_replacement")]
    replacement: Option<String>,
}

fn required_area_replacement<'de, D: serde::Deserializer<'de>>(
    value: D,
) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(value)
}

async fn change_area(
    Extension(app): Extension<App>,
    Query(scope): Query<SettingsScope>,
    Json(change): Json<AreaChange>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::change_area(
            &app.root,
            scope.board.as_deref(),
            &change.name,
            change.replacement.as_deref(),
        )
        .map(Json),
        StatusCode::OK,
    )
}

async fn add_status(
    Extension(app): Extension<App>,
    Query(scope): Query<SettingsScope>,
    Json(new): Json<NewStatus>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::add_status(&app.root, scope.board.as_deref(), &new),
        StatusCode::CREATED,
    )
}

async fn delete_status(
    Extension(app): Extension<App>,
    Query(scope): Query<SettingsScope>,
    Path(id): Path<String>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::delete_status(&app.root, scope.board.as_deref(), &id),
        StatusCode::NO_CONTENT,
    )
}

#[derive(Deserialize)]
struct Move {
    direction: Direction,
}

async fn move_status(
    Extension(app): Extension<App>,
    Query(scope): Query<SettingsScope>,
    Path(id): Path<String>,
    Json(m): Json<Move>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::move_status(&app.root, scope.board.as_deref(), &id, m.direction),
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
    Extension(app): Extension<App>,
    Path(board): Path<String>,
    Query(actor): Query<Actor>,
    Json(m): Json<MoveCard>,
) -> Response {
    let _guard = app.writer.lock().await;
    let result = task_config(&app, &actor);
    let position = m
        .before
        .as_deref()
        .map_or(CardPosition::Bottom, CardPosition::Before);
    let result = result
        .and_then(|c| c.move_card(&app.root, &board, &m.id, &m.status, position))
        .map(|_| ());
    written(result, StatusCode::NO_CONTENT)
}

// Waiting for the repository's ID lock must not block an async worker.
async fn write_new_task(
    app: App,
    actor: Actor,
    create: impl FnOnce(&Config, &FsPath) -> Result<Created, WriteError> + Send + 'static,
) -> Result<Response, Response> {
    let guard = app.writer.clone().lock_owned().await;
    let result = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        create(&task_config(&app, &actor)?, &app.root)
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())?;
    Ok(written(result.map(Json), StatusCode::CREATED))
}

async fn create_task(
    Extension(app): Extension<App>,
    Path(board): Path<String>,
    Query(actor): Query<Actor>,
    Json(task): Json<NewTask>,
) -> Result<Response, Response> {
    write_new_task(app, actor, move |config, root| {
        config.create_task(root, &board, &task)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CopyTask {
    status: String,
}

async fn copy_task(
    Extension(app): Extension<App>,
    Path((board, id)): Path<(String, String)>,
    Query(actor): Query<Actor>,
    Json(task): Json<CopyTask>,
) -> Result<Response, Response> {
    write_new_task(app, actor, move |config, root| {
        config.copy_task(root, &board, &id, &task.status)
    })
    .await
}

async fn task_details(
    Extension(app): Extension<App>,
    Path((board, id)): Path<(String, String)>,
) -> Result<Response, Response> {
    tokio::task::spawn_blocking(move || {
        let result = config(&app)?.task_details(&app.root, &board, &id).map(Json);
        Ok(written(result, StatusCode::OK))
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())?
}

async fn edit_task(
    Extension(app): Extension<App>,
    Path((board, id)): Path<(String, String)>,
    Query(actor): Query<Actor>,
    patch: Result<Json<TaskPatch>, JsonRejection>,
) -> Result<Response, Response> {
    let Json(patch) = patch.map_err(|e| match e {
        JsonRejection::JsonDataError(_) => (StatusCode::BAD_REQUEST, e.body_text()).into_response(),
        _ => e.into_response(),
    })?;
    let _guard = app.writer.lock().await;
    let result = task_config(&app, &actor)
        .and_then(|config| config.edit_task(&app.root, &board, &id, &patch));
    if matches!(result, Err(WriteError::Conflict(_))) {
        return Ok((StatusCode::CONFLICT, "the task changed on disk; reload it").into_response());
    }
    Ok(written(result.map(Json), StatusCode::OK))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskLinks {
    version: String,
    change: tasklode_core::LinkChange,
}

async fn change_links(
    Extension(app): Extension<App>,
    Path((board, id)): Path<(String, String)>,
    Query(actor): Query<Actor>,
    Json(patch): Json<TaskLinks>,
) -> Response {
    let _guard = app.writer.lock().await;
    let result = task_config(&app, &actor).and_then(|config| {
        config.change_links(&app.root, &board, &id, Some(&patch.version), &patch.change)
    });
    written(result, StatusCode::NO_CONTENT)
}

async fn add_note(
    Extension(app): Extension<App>,
    Path((board, id)): Path<(String, String)>,
    Query(actor): Query<Actor>,
    Json(note): Json<NewNote>,
) -> Result<Response, Response> {
    let _guard = app.writer.lock().await;
    let result =
        task_config(&app, &actor).and_then(|config| config.add_note(&app.root, &board, &id, &note));
    if matches!(result, Err(WriteError::Conflict(_))) {
        return Ok((StatusCode::CONFLICT, "the task changed on disk; reload it").into_response());
    }
    Ok(written(result.map(Json), StatusCode::OK))
}

async fn archive_column(
    Extension(app): Extension<App>,
    Path((board, status)): Path<(String, String)>,
    Query(actor): Query<Actor>,
) -> Response {
    let _guard = app.writer.lock().await;
    let result = task_config(&app, &actor);
    let result = result
        .and_then(|c| c.archive_column(&app.root, &board, &status))
        .map(|archived| Json(serde_json::json!({ "archived": archived })));
    written(result, StatusCode::OK)
}

async fn archive_task(
    Extension(app): Extension<App>,
    Path((board, id)): Path<(String, String)>,
    Query(actor): Query<Actor>,
) -> Result<Response, Response> {
    let _guard = app.writer.lock().await;
    let result =
        task_config(&app, &actor).and_then(|config| config.archive_task(&app.root, &board, &id));
    Ok(written(result, StatusCode::NO_CONTENT))
}

async fn restore_task(
    Extension(app): Extension<App>,
    Path((board, id)): Path<(String, String)>,
    Query(actor): Query<Actor>,
) -> Result<Response, Response> {
    let _guard = app.writer.lock().await;
    let result =
        task_config(&app, &actor).and_then(|config| config.restore_task(&app.root, &board, &id));
    Ok(written(result.map(|_| ()), StatusCode::NO_CONTENT))
}

async fn open_task(
    Extension(app): Extension<App>,
    Path((board, id)): Path<(String, String)>,
) -> Result<Response, Response> {
    let result = config(&app)?
        .task_details(&app.root, &board, &id)
        .and_then(|task| {
            let root = app
                .root
                .canonicalize()
                .map_err(|e| WriteError::File(e.to_string()))?;
            let path = root.join(task.card.path).canonicalize().map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    WriteError::NotFound(format!("no task `{id}`"))
                } else {
                    WriteError::File(format!("cannot resolve task file: {e}"))
                }
            })?;
            if !path.starts_with(root) || path.extension().is_none_or(|ext| ext != "md") {
                return Err(WriteError::Invalid(
                    "the task must resolve to a Markdown file inside the repository".into(),
                ));
            }
            open_file(&path)
                .map_err(|e| WriteError::File(format!("cannot open the task in an editor: {e}")))
        });
    Ok(written(result, StatusCode::NO_CONTENT))
}

fn open_file(path: &FsPath) -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    let mut command = Command::new("xdg-open");
    #[cfg(target_os = "macos")]
    let mut command = Command::new("open");
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    command.arg(path);

    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;

        let path = path
            .to_str()
            .filter(|path| !path.contains(|c: char| c == '%' || c == '"' || c.is_control()))
            .ok_or_else(|| std::io::Error::other("the file path cannot be passed safely to cmd"))?;
        let path = if let Some(unc) = path.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{unc}")
        } else {
            path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()
        };
        let system = std::env::var_os("SystemRoot")
            .ok_or_else(|| std::io::Error::other("SystemRoot is missing"))?;
        let mut command = Command::new(PathBuf::from(system).join("System32/cmd.exe"));
        // cmd expands percent variables even inside quotes. Disable delayed expansion as well.
        command
            .args(["/D", "/V:OFF", "/C", "start"])
            .raw_arg(r#""""#)
            .raw_arg(format!(r#""{path}""#));
        command
    };

    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    {
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        // Reap the launcher in the background so the request never waits for the editor.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    Err(std::io::Error::other(format!(
        "no default opener for {}",
        path.display()
    )))
}

async fn asset(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path == "api" || path.starts_with("api/") {
        return (StatusCode::NOT_FOUND, "API endpoint not found").into_response();
    }
    let file = Assets::get(path);
    if path == "theme.js" && file.is_none() {
        return (
            [(header::CONTENT_TYPE, "text/javascript")],
            include_str!("../../../web/public/theme.js"),
        )
            .into_response();
    }
    let Some((file, path)) = file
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
    use axum::http::Method;
    use tasklode_core::board_fingerprint;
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
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({
                "project_name": "demo",
                "configured_name": null,
                "folder_name": "demo",
                "read_only": false,
                "boards": [{ "id": "main", "path": ".tasklode/boards/main", "open_count": 4 }]
            })
        );
        let (status, body) = get("/api/boards/main", "localhost:4280").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains(r#""id":"TL-2""#) && body.contains(r#""invalid":[{"#));
        let board: serde_json::Value = serde_json::from_str(&body).unwrap();
        let card = board["cards"]
            .as_array()
            .unwrap()
            .iter()
            .find(|card| card["id"] == "TL-2")
            .unwrap();
        assert_eq!(card["created"], "2026-12-05");
        assert_eq!(
            get("/api/boards/x", "127.0.0.1:4280").await.0,
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn board_reports_locks_and_returns_rule_errors_to_drag_requests() {
        let root = std::env::temp_dir().join(format!("tasklode-rules-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        Config::init(&root, "board", "TL").unwrap().unwrap();
        let config = root.join(".tasklode/config.yml");
        let base = std::fs::read_to_string(&config).unwrap();
        let path = root.join("board/one.md");
        let original = "---\ntype: task\nid: TL-1\ntitle: First\ntask_status: todo\ncreated: 2026-01-01\n---\n";
        std::fs::write(&path, original).unwrap();
        for locked in [false, true] {
            std::fs::write(
                &config,
                format!("{base}    locked: {locked}\nrules: {{human_only: [done]}}\n"),
            )
            .unwrap();
            let app = router(root.clone(), 4280, false);
            let res = app
                .clone()
                .oneshot(write(Method::GET, "/api/boards/main", ""))
                .await
                .unwrap();
            let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
            let board: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(board["read_only"], locked);
            let res = app
                .oneshot(write(
                    Method::POST,
                    "/api/boards/main/move",
                    r#"{"id":"TL-1","status":"done"}"#,
                ))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::CONFLICT);
            let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
            assert!(String::from_utf8_lossy(&body).contains(if locked {
                "locked:"
            } else {
                "human_only"
            }));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn board_diagnostics_omit_ordinary_notes() {
        let root =
            std::env::temp_dir().join(format!("tasklode-server-notes-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        Config::init(&root, "notes", "TL").unwrap().unwrap();
        std::fs::write(
            root.join("notes/reference.md"),
            "---\ntype: reference\n---\n",
        )
        .unwrap();
        std::fs::write(root.join("notes/broken-task.md"), "---\ntype: task\n---\n").unwrap();

        let response = router(root.clone(), 4280, false)
            .oneshot(write(Method::GET, "/api/boards/main", ""))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let board: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(board["cards"], serde_json::json!([]));
        assert_eq!(
            board["invalid"],
            serde_json::json!([
                { "path": "notes/broken-task.md", "error": "missing `task_status`" }
            ])
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn adds_security_headers_to_assets_and_api_responses() {
        let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/demo"));
        let app = router(root, 4280, false);
        for (path, host, status, mime) in [
            (
                "/theme.js",
                "localhost:4280",
                StatusCode::OK,
                "text/javascript",
            ),
            (
                "/api/boards",
                "localhost:4280",
                StatusCode::OK,
                "application/json",
            ),
            (
                "/api/boards",
                "foreign.example",
                StatusCode::FORBIDDEN,
                "text/plain; charset=utf-8",
            ),
        ] {
            let req = Request::get(path)
                .header(header::HOST, host)
                .body(Body::empty())
                .unwrap();
            let response = app.clone().oneshot(req).await.unwrap();
            assert_eq!(response.status(), status);
            let headers = response.headers();
            assert_eq!(headers[header::CONTENT_TYPE], mime);
            assert_eq!(
                headers[header::CONTENT_SECURITY_POLICY],
                CONTENT_SECURITY_POLICY
            );
            assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
            assert_eq!(headers["x-dns-prefetch-control"], "off");
            assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");
        }
    }

    #[tokio::test]
    async fn changes_returns_the_current_fingerprint_without_waiting_for_a_stale_client() {
        let host = "127.0.0.1:4280";
        let (status, body) =
            tokio::time::timeout(Duration::from_secs(2), get("/api/changes?since=old", host))
                .await
                .expect("an old fingerprint must not wait for the long-poll timeout");
        assert_eq!(status, StatusCode::OK);
        let payload: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(payload["fingerprint"].as_str().unwrap().len(), 16);
        assert_eq!(get("/api/changes", host).await, (status, body));
    }

    #[tokio::test]
    async fn external_edit_wakes_all_read_only_clients() {
        let root = std::env::temp_dir().join(format!("tasklode-polls-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".tasklode")).unwrap();
        std::fs::write(
            root.join(".tasklode/config.yml"),
            "statuses: [todo]\nboards: [{ id: main, path: . }]\n",
        )
        .unwrap();
        let task = root.join("TL-1.md");
        let text = "---\ntype: task\nid: TL-1\ntitle: First\ntask_status: todo\ncreated: 2026-01-01\n---\n";
        std::fs::write(&task, text).unwrap();
        let app = router(root.clone(), 4280, true);
        let uri = format!("/api/changes?since={}", board_fingerprint(&root));
        let mut polls = Vec::new();
        for _ in 0..5 {
            polls.push(tokio::spawn(app.clone().oneshot(write(
                Method::GET,
                &uri,
                "",
            ))));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(polls.iter().all(|poll| !poll.is_finished()));
        std::fs::write(task, format!("{text}Changed outside the browser")).unwrap();
        let expected = board_fingerprint(&root);
        for poll in polls {
            let reply = tokio::time::timeout(Duration::from_secs(2), poll)
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            let body = to_bytes(reply.into_body(), usize::MAX).await.unwrap();
            let payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(payload["fingerprint"], expected);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    async fn send(root: PathBuf, req: Request) -> StatusCode {
        router(root, 4280, false)
            .oneshot(req)
            .await
            .unwrap()
            .status()
    }

    fn patch(host: &str, origin: Option<&str>, content_type: &str, body: &str) -> Request {
        let mut req = Request::patch("/api/statuses/todo")
            .header(header::HOST, host)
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
            (Some("http://localhost:4280"), json, StatusCode::FORBIDDEN),
            (
                Some("http://127.0.0.1:4280"),
                "text/plain",
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
            ),
        ] {
            assert_eq!(
                send(
                    dir.clone(),
                    patch("127.0.0.1:4280", origin, content_type, body)
                )
                .await,
                expected
            );
        }
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            "statuses: [todo, done]\nboards: []\n"
        );

        let ok = patch("localhost:4280", Some("http://localhost:4280"), json, body);
        assert_eq!(send(dir.clone(), ok).await, StatusCode::NO_CONTENT);
        assert!(
            std::fs::read_to_string(&config)
                .unwrap()
                .contains("name: To do\n")
        );
        let bad = patch(
            "localhost:4280",
            Some("http://localhost:4280"),
            json,
            r#"{"color": "teal"}"#,
        );
        assert_eq!(send(dir.clone(), bad).await, StatusCode::BAD_REQUEST);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn routes_registered_repositories_and_guards_their_writes() {
        use tasklode_core::repositories;

        let dir = std::env::temp_dir().join(format!("tasklode-routing-{}", std::process::id()));
        let list = dir.join("config/repos.json");
        let first = dir.join("first");
        let second = dir.join("second");
        let app = repository_router(routing::Access::new(
            Repositories::All(list.clone()),
            4280,
            false,
        ));
        let send = |req| app.clone().oneshot(req);
        let read = |path, host, repo| {
            let mut req = Request::get(path).header(header::HOST, host);
            if let Some(repo) = repo {
                req = req.header("x-tasklode-repository", repo);
            }
            req.body(Body::empty()).unwrap()
        };
        let response = send(read("/api/repositories", "tasklode.localhost:4280", None))
            .await
            .unwrap();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"repos":[],"pinned":null})
        );

        let before = "statuses: [todo, done]\nboards: []\n";
        for root in [&first, &second] {
            std::fs::create_dir_all(root.join(".tasklode")).unwrap();
            std::fs::write(root.join(".tasklode/config.yml"), before).unwrap();
            repositories::add(&list, root).unwrap();
        }
        let response = send(read(
            "/api/repositories",
            "second.tasklode.localhost:4280",
            None,
        ))
        .await
        .unwrap();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"repos":[],"pinned":"second"})
        );
        let probe = Request::head("/api/repositories")
            .header(header::HOST, "tasklode.localhost:4280")
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            send(probe).await.unwrap().headers()["x-tasklode-service"],
            "all"
        );

        for (host, repo, root) in [
            ("tasklode.localhost:4280", None, &first),
            ("tasklode.localhost:4280", Some("second"), &second),
            ("SECOND.tasklode.localhost:4280", None, &second),
            ("other.localhost:4280", None, &first),
        ] {
            let response = send(read("/api/about", host, repo)).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let data = serde_json::from_slice::<serde_json::Value>(&body).unwrap();
            assert_eq!(
                data["path"],
                root.canonicalize().unwrap().to_string_lossy().as_ref()
            );
        }
        for host in [
            "tasklode.localhost.example:4280",
            "evil.example:4280",
            "localhost:4281",
            "localhost",
            ".localhost:4280",
            "foo..localhost:4280",
            "user@localhost:4280",
        ] {
            assert_eq!(
                send(read("/api/about", host, None)).await.unwrap().status(),
                StatusCode::FORBIDDEN,
                "{host}"
            );
        }
        let mut duplicate = read("/api/about", "localhost:4280", None);
        duplicate
            .headers_mut()
            .append(header::HOST, HeaderValue::from_static("evil.example:4280"));
        assert_eq!(
            send(duplicate).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            send(read(
                "/api/about",
                "first.tasklode.localhost:4280",
                Some("second")
            ))
            .await
            .unwrap()
            .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            send(read("/", "missing.tasklode.localhost:4280", None))
                .await
                .unwrap()
                .status(),
            StatusCode::NOT_FOUND
        );

        for (origin, content_type, status) in [
            (
                "http://first.tasklode.localhost:4280",
                "application/json",
                StatusCode::FORBIDDEN,
            ),
            (
                "http://second.tasklode.localhost:4280",
                "text/plain",
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
            ),
            (
                "http://second.tasklode.localhost:4280",
                "application/json",
                StatusCode::NO_CONTENT,
            ),
        ] {
            let req = patch(
                "second.tasklode.localhost:4280",
                Some(origin),
                content_type,
                r#"{"name":"Waiting"}"#,
            );
            assert_eq!(send(req).await.unwrap().status(), status);
        }
        let first_config = first.join(".tasklode/config.yml");
        assert_eq!(std::fs::read_to_string(first_config).unwrap(), before);
        assert!(
            std::fs::read_to_string(second.join(".tasklode/config.yml"))
                .unwrap()
                .contains("Waiting")
        );
        std::fs::remove_file(first.join(".tasklode/config.yml")).unwrap();
        let response = send(read("/api/about", "tasklode.localhost:4280", None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let about: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let second_path = second.canonicalize().unwrap();
        assert_eq!(about["path"], serde_json::json!(second_path));
        std::fs::remove_dir_all(&second).unwrap();
        let response = send(read("/api/repositories", "tasklode.localhost:4280", None))
            .await
            .unwrap();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let catalog: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            catalog["repos"][0]["warning"],
            ".tasklode/config.yml is missing or inaccessible"
        );
        assert_eq!(
            catalog["repos"][1]["warning"],
            "Repository folder is missing or inaccessible"
        );
        for (host, repo) in [
            ("tasklode.localhost:4280", Some("first")),
            ("second.tasklode.localhost:4280", None),
        ] {
            assert_eq!(
                send(read("/api/boards", host, repo))
                    .await
                    .unwrap()
                    .status(),
                StatusCode::GONE
            );
        }
        let response = send(read(
            "/api/repositories",
            "second.tasklode.localhost:4280",
            None,
        ))
        .await
        .unwrap();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let pinned: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(pinned["repos"][0], catalog["repos"][1]);
        assert_eq!(pinned["repos"][0]["path"], serde_json::json!(second_path));
        std::fs::write(first.join(".tasklode/config.yml"), before).unwrap();
        assert_eq!(
            send(read("/api/boards", "tasklode.localhost:4280", None))
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
        let response = send(read("/api/repositories", "tasklode.localhost:4280", None))
            .await
            .unwrap();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let restored: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            restored["repos"][0],
            serde_json::json!({"slug": "first", "name": "first"})
        );
        repositories::remove(&list, &second).unwrap();
        assert_eq!(
            send(read(
                "/api/about",
                "tasklode.localhost:4280",
                Some("second")
            ))
            .await
            .unwrap()
            .status(),
            StatusCode::NOT_FOUND
        );
        std::fs::remove_dir_all(dir).unwrap();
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
    async fn previews_and_imports_a_board_preserving_the_source() {
        let root =
            std::env::temp_dir().join(format!("tasklode-board-import-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        Config::init(&root, "main", "TL").unwrap().unwrap();
        let source = root.join("TODO-www.yml");
        let original = "# Keep this comment\r\n- title: Check layout\r\n";
        std::fs::write(&source, original).unwrap();
        let version = Config::board_settings(&root).unwrap().version;
        let mut input = serde_json::json!({ "path": "TODO-www.yml", "version": version, "mark_migrated": true });
        let app = router(root.clone(), 4280, false);
        let send = |input: &serde_json::Value| {
            app.clone().oneshot(write(
                Method::POST,
                "/api/settings/board-import",
                &input.to_string(),
            ))
        };

        let preview = send(&input).await.unwrap();
        let status = preview.status();
        let body = to_bytes(preview.into_body(), usize::MAX).await.unwrap();
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        let preview: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(preview["id"], "todo-www");
        assert_eq!(preview["columns"]["todo"], 1);
        assert!(
            Config::load(&root)
                .unwrap()
                .load_board(&root, "todo-www")
                .is_none()
        );
        assert_eq!(std::fs::read_to_string(&source).unwrap(), original);
        input["source_version"] = "stale".into();
        assert_eq!(send(&input).await.unwrap().status(), StatusCode::CONFLICT);
        input["source_version"] = preview["source_version"].clone();
        assert_eq!(send(&input).await.unwrap().status(), StatusCode::CREATED);
        let marked = std::fs::read_to_string(&source).unwrap();
        assert!(marked.starts_with("# MIGRATED TO TASKLODE"));
        assert!(marked.ends_with(original));
        let board = Config::load(&root)
            .unwrap()
            .load_board(&root, "todo-www")
            .unwrap();
        assert_eq!(board.cards[0].title, "Check layout");
        tasklode_core::Setup::undo(&root, false).unwrap();
        assert_eq!(std::fs::read_to_string(&source).unwrap(), original);
        input["path"] = "../TODO-www.yml".into();
        assert_eq!(
            send(&input).await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test]
    async fn board_import_checks_backlog_snapshot_and_leaves_sources_unchanged() {
        let root = std::env::temp_dir().join(format!("tasklode-backlog-{}", std::process::id()));
        std::fs::create_dir_all(root.join("backlog/tasks")).unwrap();
        Config::init(&root, "main", "TL").unwrap().unwrap();
        let file = root.join("backlog/tasks/task-1.md");
        let text = "---\nid: TASK-1\ntitle: Water mint\nstatus: To Do\n---\n";
        std::fs::write(&file, text).unwrap();
        let mut input = serde_json::json!({
            "path": "backlog", "format": "backlog-md", "mark_migrated": true,
            "version": Config::board_settings(&root).unwrap().version,
        });
        let app = router(root.clone(), 4280, false);
        let send = |input: &serde_json::Value| {
            app.clone().oneshot(write(
                Method::POST,
                "/api/settings/board-import",
                &input.to_string(),
            ))
        };
        let response = send(&input).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let preview: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(preview["columns"]["todo"], 1);
        input["source_version"] = preview["source_version"].clone();
        std::fs::write(&file, format!("{text}Changed")).unwrap();
        assert_eq!(send(&input).await.unwrap().status(), StatusCode::CONFLICT);
        std::fs::write(&file, text).unwrap();
        assert_eq!(send(&input).await.unwrap().status(), StatusCode::CREATED);
        assert_eq!(std::fs::read_to_string(file).unwrap(), text);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test]
    async fn manages_board_folders_with_version_and_http_checks() {
        let root =
            std::env::temp_dir().join(format!("tasklode-board-folders-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".tasklode")).unwrap();
        let config_path = root.join(".tasklode/config.yml");
        let before = "# Settings\nstatuses: [todo]\nboards: [{ id: main, path: notes, custom: keep }]\nextra: 'untouched' # comment\n";
        std::fs::write(&config_path, before).unwrap();
        let app = router(root.clone(), 4280, false);
        let path = "/api/settings/boards";
        let list = || async {
            let result = app
                .clone()
                .oneshot(write(Method::GET, path, ""))
                .await
                .unwrap();
            assert_eq!(result.status(), StatusCode::OK);
            serde_json::from_slice::<serde_json::Value>(
                &to_bytes(result.into_body(), usize::MAX).await.unwrap(),
            )
            .unwrap()
        };
        let initial = list().await;
        assert_eq!(initial["default_board"], "main");
        assert_eq!(
            initial["boards"],
            serde_json::json!([{"id":"main","path":"notes","task_count":0}])
        );
        let add = |folder| {
            serde_json::json!({"id":"work","path":folder,"version":initial["version"]}).to_string()
        };
        for (header, value, status) in [
            (header::HOST, "other.test:4280", StatusCode::FORBIDDEN),
            (header::ORIGIN, "http://other.test", StatusCode::FORBIDDEN),
            (
                header::CONTENT_TYPE,
                "text/plain",
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
            ),
        ] {
            let mut request = write(Method::POST, path, &add("work"));
            request
                .headers_mut()
                .insert(header, HeaderValue::from_static(value));
            assert_eq!(app.clone().oneshot(request).await.unwrap().status(), status);
        }
        for folder in [
            "../elsewhere",
            "/elsewhere",
            ".tasklode/config.tasklode-tmp",
        ] {
            let request = write(Method::POST, path, &add(folder));
            assert_eq!(
                app.clone().oneshot(request).await.unwrap().status(),
                StatusCode::BAD_REQUEST
            );
        }
        #[cfg(unix)]
        {
            let outside = root.parent().unwrap();
            std::os::unix::fs::symlink(outside, root.join("outside")).unwrap();
            let request = write(Method::POST, path, &add("outside"));
            assert_eq!(
                app.clone().oneshot(request).await.unwrap().status(),
                StatusCode::BAD_REQUEST
            );
        }
        assert_eq!(std::fs::read_to_string(&config_path).unwrap(), before);
        assert_eq!(
            app.clone()
                .oneshot(write(Method::POST, path, &add(r"new\\work\\")))
                .await
                .unwrap()
                .status(),
            StatusCode::CREATED
        );
        let task = root.join("new/work/existing.md");
        let content = "---\ntype: task\nid: TL-1\ntitle: Example\ntask_status: todo\ncreated: 2000-01-01\narchived: true\n---\nBody\n";
        std::fs::write(&task, content).unwrap();
        let updated = list().await;
        assert_eq!(
            updated["boards"][1],
            serde_json::json!({"id":"work","path":"new/work","task_count":1})
        );
        let rename = |version| {
            serde_json::json!({"id":"work","replacement":"other","version":version}).to_string()
        };
        assert_eq!(
            app.clone()
                .oneshot(write(Method::PATCH, path, &rename(&initial["version"])))
                .await
                .unwrap()
                .status(),
            StatusCode::CONFLICT
        );
        assert_eq!(
            app.clone()
                .oneshot(write(Method::PATCH, path, &rename(&updated["version"])))
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
        let renamed = list().await;
        assert_eq!(renamed["boards"][1]["id"], "other");

        for (folder, version, status) in [
            ("../outside", &renamed["version"], StatusCode::BAD_REQUEST),
            ("new/repointed", &updated["version"], StatusCode::CONFLICT),
            (
                r"new\repointed",
                &renamed["version"],
                StatusCode::NO_CONTENT,
            ),
        ] {
            let change =
                serde_json::json!({"id":"other","path":folder,"version":version}).to_string();
            assert_eq!(
                app.clone()
                    .oneshot(write(Method::PATCH, path, &change))
                    .await
                    .unwrap()
                    .status(),
                status
            );
            assert_eq!(std::fs::read_to_string(&task).unwrap(), content);
        }
        assert!(root.join("new/repointed").is_dir());
        assert_eq!(
            list().await["boards"][1],
            serde_json::json!({"id":"other","path":"new/repointed","task_count":0})
        );
        let response = app
            .clone()
            .oneshot(write(Method::GET, "/api/boards", ""))
            .await
            .unwrap();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let options: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            options["boards"][1],
            serde_json::json!({"id":"other","path":"new/repointed","open_count":0})
        );

        let config = std::fs::read_to_string(&config_path).unwrap();
        let config = config.replacen("\nboards:", "\ndefault_board: other\nboards:", 1);
        std::fs::write(&config_path, config).unwrap();
        assert_eq!(list().await["default_board"], "other");

        for id in ["other", "main"] {
            let current = list().await;
            let remove = serde_json::json!({"id":id,"version":current["version"]}).to_string();
            assert_eq!(
                app.clone()
                    .oneshot(write(Method::DELETE, path, &remove))
                    .await
                    .unwrap()
                    .status(),
                StatusCode::NO_CONTENT
            );
            assert_eq!(std::fs::read_to_string(&task).unwrap(), content);
            let config = std::fs::read_to_string(&config_path).unwrap();
            assert!(config.starts_with("# Settings\nstatuses: [todo]\n"));
            assert!(config.ends_with("extra: 'untouched' # comment\n"));
            if id == "other" {
                assert!(config.contains("custom: keep"));
            }
        }
        assert_eq!(list().await["boards"], serde_json::json!([]));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn read_only_server_refuses_notes_and_git_commits() {
        let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/demo"));
        let app = router(root, 4280, true);
        for (path, body) in [
            ("/api/git/commit", r#"{"message":"Update tasks"}"#),
            (
                "/api/boards/main/tasks/TL-2/notes",
                r#"{"version":"old","text":"New note"}"#,
            ),
        ] {
            let response = app
                .clone()
                .oneshot(write(Method::POST, path, body))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
    }

    #[tokio::test]
    async fn repairs_duplicates_on_board_load_and_when_polled_but_preserves_read_only() {
        let dir =
            std::env::temp_dir().join(format!("tasklode-server-renumber-{}", std::process::id()));
        let folder = dir.join(".tasklode/b");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            dir.join(".tasklode/config.yml"),
            "statuses: [todo]\nboards: [{ id: main, path: .tasklode/b }]\n",
        )
        .unwrap();
        let task = "---\ntype: task\nid: TL-1\ntitle: First\ntask_status: todo\ncreated: 2026-01-01\n---\n\nBody\n";
        let duplicate = folder.join("TL-1-z.md");
        std::fs::write(folder.join("TL-1-a.md"), task).unwrap();
        std::fs::write(&duplicate, task).unwrap();

        let read_only = router(dir.clone(), 4280, true);
        let request = |path| write(Method::GET, path, "");
        read_only
            .oneshot(request("/api/boards/main"))
            .await
            .unwrap();
        assert!(duplicate.exists());

        let app = router(dir.clone(), 4280, false);
        let response = app
            .clone()
            .oneshot(request("/api/boards/main"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(folder.join("TL-2-z.md").exists());
        assert!(!duplicate.exists());

        let last = board_fingerprint(&dir);
        let uri = format!("/api/changes?since={last}");
        let mut poll = std::pin::pin!(app.oneshot(request(&uri)));
        tokio::select! {
            _ = &mut poll => panic!("a matching fingerprint must wait for a change"),
            _ = tokio::time::sleep(Duration::from_millis(100)) => {}
        }
        let second_duplicate = folder.join("TL-1-y.md");
        std::fs::write(&second_duplicate, task).unwrap();
        let reply = tokio::time::timeout(Duration::from_secs(2), &mut poll)
            .await
            .unwrap()
            .unwrap();
        let body = to_bytes(reply.into_body(), usize::MAX).await.unwrap();
        let changes: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(changes["renumbered"][0]["old_id"], "TL-1");
        assert_eq!(changes["renumbered"][0]["new_id"], "TL-3");
        assert_eq!(changes["fingerprint"], board_fingerprint(&dir));
        assert!(folder.join("TL-3-y.md").exists());
        assert!(!second_duplicate.exists());

        // Run the same watcher used by serve with no HTTP requests.
        let repairs = renumber::Repairs::default();
        let repos = Repositories::Single(Arc::new(dir.clone()));
        let writer = Arc::default();
        let mut watch = std::pin::pin!(repairs.watch(&repos, &writer));
        std::fs::write(&duplicate, task).unwrap();
        tokio::select! {
            _ = &mut watch => panic!("watcher exited"),
            _ = async {
                tokio::time::timeout(Duration::from_secs(2), async {
                    while duplicate.exists() {
                        tokio::time::sleep(Duration::from_millis(25)).await;
                    }
                }).await.unwrap();
            } => {}
        }
        assert!(folder.join("TL-4-z.md").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn scheduled_moves_respect_read_only_and_report_rule_refusals() {
        let dir =
            std::env::temp_dir().join(format!("tasklode-server-schedule-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".tasklode/b")).unwrap();
        std::fs::write(dir.join(".tasklode/config.yml"),"statuses: [todo, doing, done]\nrules: {human_only: [done]}\nboards: [{id: main, path: .tasklode/b}]\n").unwrap();
        let task = "---\ntype: task\nid: TL-1\ntitle: Check\ntask_status: todo\ncreated: 2020-01-01\nscheduled_moves: [{at: 2020-01-01, to: doing}]\n---\n";
        let path = dir.join(".tasklode/b/TL-1.md");
        std::fs::write(&path, task).unwrap();
        std::fs::write(
            dir.join(".tasklode/b/TL-2.md"),
            task.replace("TL-1", "TL-2").replace("doing", "done"),
        )
        .unwrap();
        let request = || write(Method::GET, "/api/boards/main", "");
        router(dir.clone(), 4280, true)
            .oneshot(request())
            .await
            .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), task);
        let response = router(dir.clone(), 4280, false)
            .oneshot(request())
            .await
            .unwrap();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let board: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(
            board["link_problems"][0]["error"]
                .as_str()
                .unwrap()
                .contains("human_only")
        );
        let moved = std::fs::read_to_string(path).unwrap();
        assert!(moved.contains("task_status: doing") && !moved.contains("scheduled_moves"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn auto_archives_overdue_tasks_on_board_load_but_not_read_only() {
        let dir = std::env::temp_dir().join(format!(
            "tasklode-server-auto-archive-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".tasklode/b")).unwrap();
        std::fs::write(
            dir.join(".tasklode/config.yml"),
            "statuses:\n  - todo\n  - id: done\n    auto_archive_days: 7\nboards: [{ id: main, path: .tasklode/b }]\n",
        )
        .unwrap();
        let old = "---\ntype: task\nid: TL-1\ntitle: Old\ntask_status: done\ncreated: 2020-01-01\nstatus_since: \"2020-01-02T00:00:00Z\"\n---\n\nBody\n";
        let path = dir.join(".tasklode/b/TL-1-old.md");
        std::fs::write(&path, old).unwrap();
        let fresh = dir.join(".tasklode/b/TL-2-fresh.md");
        std::fs::write(
            &fresh,
            old.replace("TL-1", "TL-2")
                .replace("2020-01-02", "2999-01-01"),
        )
        .unwrap();
        let request = |path| write(Method::GET, path, "");

        router(dir.clone(), 4280, true)
            .oneshot(request("/api/boards/main"))
            .await
            .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);

        let response = router(dir.clone(), 4280, false)
            .oneshot(request("/api/changes"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("archived: true"), "{text}");
        assert!(
            !std::fs::read_to_string(&fresh)
                .unwrap()
                .contains("archived")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn archives_a_single_task_and_wakes_the_long_poll() {
        let dir =
            std::env::temp_dir().join(format!("tasklode-server-archive-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".tasklode/b")).unwrap();
        std::fs::write(
            dir.join(".tasklode/config.yml"),
            "statuses: [todo]\nboards: [{ id: main, path: .tasklode/b }]\n",
        )
        .unwrap();
        let task = "---\ntype: task\nid: TL-1\ntitle: First\ntask_status: todo\ncreated: 2026-12-10\n---\n\nBody\n";
        let path = dir.join(".tasklode/b/TL-1-first.md");
        std::fs::write(&path, task).unwrap();
        let other_path = dir.join(".tasklode/b/TL-2-second.md");
        let other = task.replace("TL-1", "TL-2");
        std::fs::write(&other_path, &other).unwrap();
        let fingerprint = board_fingerprint(&dir);
        let app = router(dir.clone(), 4280, false);
        let request = write(
            Method::GET,
            &format!("/api/changes?since={fingerprint}"),
            "",
        );
        let poll = app.clone().oneshot(request);
        tokio::pin!(poll);
        tokio::select! {
            _ = &mut poll => panic!("a matching fingerprint must wait for a change"),
            _ = tokio::time::sleep(Duration::from_millis(100)) => {}
        }

        let archive = "/api/boards/main/tasks/TL-1/archive";
        assert_eq!(
            send(dir.clone(), write(Method::POST, archive, "")).await,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            send(dir.clone(), write(Method::POST, archive, "")).await,
            StatusCode::NOT_FOUND
        );
        let reply = tokio::time::timeout(Duration::from_secs(2), &mut poll)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(reply.status(), StatusCode::OK);
        let body = to_bytes(reply.into_body(), usize::MAX).await.unwrap();
        let payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(payload["fingerprint"], board_fingerprint(&dir));
        assert_ne!(payload["fingerprint"], fingerprint);

        let archived = std::fs::read_to_string(path).unwrap();
        assert!(archived.contains("\narchived: true\nupdated: \""));
        assert!(archived.ends_with("\n---\n\nBody\n"));
        assert_eq!(std::fs::read_to_string(other_path).unwrap(), other);

        let archived_url = "/api/boards/main/archived";
        let restore = "/api/boards/main/tasks/TL-1/restore";
        let read_only = router(dir.clone(), 4280, true);
        let res = read_only
            .clone()
            .oneshot(write(Method::GET, archived_url, ""))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        let cards: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(cards.as_array().unwrap().len(), 1);
        assert_eq!(cards[0]["id"], "TL-1");
        assert_eq!(cards[0]["status"], "todo");
        assert!(cards[0]["updated"].as_str().is_some());
        assert_eq!(
            read_only
                .oneshot(write(Method::POST, restore, ""))
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            send(dir.clone(), write(Method::POST, restore, "")).await,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            send(dir.clone(), write(Method::POST, restore, "")).await,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            send(
                dir.clone(),
                write(Method::GET, "/api/boards/unknown/archived", "")
            )
            .await,
            StatusCode::NOT_FOUND
        );
        let res = app
            .oneshot(write(Method::GET, "/api/boards/main", ""))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        let board: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(board["archived_count"], 0);
        let mut restored = board["cards"][0].clone();
        assert!(restored["updated"].as_str().is_some());
        assert_ne!(restored["version"], cards[0]["version"]);
        restored["updated"] = cards[0]["updated"].clone();
        restored["version"] = cards[0]["version"].clone();
        // Restoring starts a new stay in the column for auto-archive.
        assert!(
            restored
                .as_object_mut()
                .unwrap()
                .remove("status_since")
                .is_some()
        );
        assert_eq!(restored, cards[0]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn opens_only_a_known_task_on_a_writable_server() {
        let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/demo"));
        let unknown = "/api/boards/main/tasks/TL-404/open";
        assert_eq!(
            send(root.clone(), write(Method::POST, unknown, "")).await,
            StatusCode::NOT_FOUND
        );
        for action in ["open", "archive"] {
            let path = format!("/api/boards/main/tasks/TL-3/{action}");
            let req = write(Method::POST, &path, "");
            let response = router(root.clone(), 4280, true).oneshot(req).await.unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
    }

    #[tokio::test]
    async fn task_link_route_writes_checked_versions_and_exposes_links_and_diagnostics() {
        let root =
            std::env::temp_dir().join(format!("tasklode-server-links-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        Config::init(&root, "tasks", "TL").unwrap().unwrap();
        let card = "---\r\ntype: task\r\nid: TL-1\r\ntitle: Build a planter\r\ntask_status: in-progress\r\ncreated: 2000-01-01\r\ncustom: [keep] # comment\r\n---\r\nNotes without a final newline";
        let owner = root.join("tasks/owner.md");
        std::fs::write(&owner, card).unwrap();
        std::fs::write(
            root.join("tasks/blocker.md"),
            card.replace("TL-1", "TL-2")
                .replace("Build a planter", "Buy boards")
                .replace("in-progress", "todo"),
        )
        .unwrap();

        let app = router(root.clone(), 4280, false);
        let config = Config::load(&root).unwrap();
        let initial = config.task_details(&root, "main", "TL-1").unwrap();
        let patch = serde_json::json!({
            "version": initial.card.version,
            "change": {"kind": "blocked_by", "ids": ["TL-2"], "remove": false}
        })
        .to_string();
        let path = "/api/boards/main/tasks/TL-1/links";
        for (router, expected) in [
            (router(root.clone(), 4280, true), StatusCode::FORBIDDEN),
            (app.clone(), StatusCode::NO_CONTENT),
            (app.clone(), StatusCode::CONFLICT),
        ] {
            let response = router
                .oneshot(write(Method::PATCH, path, &patch))
                .await
                .unwrap();
            assert_eq!(response.status(), expected);
        }
        let saved = std::fs::read_to_string(&owner).unwrap();
        let unstamped: String = saved
            .split_inclusive('\n')
            .filter(|line| !line.starts_with("updated: "))
            .collect();
        assert_eq!(
            unstamped,
            card.replace(
                "custom: [keep] # comment\r\n",
                "custom: [keep] # comment\r\nblocked_by: [TL-2]\r\n"
            )
        );

        let response = app
            .oneshot(write(Method::GET, "/api/boards/main", ""))
            .await
            .unwrap();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let board: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(board["cards"][0]["blocks"], serde_json::json!(["TL-1"]));
        assert_eq!(board["cards"][1]["ready"], false);
        assert_eq!(board["link_problems"][0]["warning"], true);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn agent_queue_settings_validate_and_write_together() {
        let dir = std::env::temp_dir().join(format!(
            "tasklode-server-agent-queue-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(dir.join(".tasklode")).unwrap();
        let path = dir.join(".tasklode/config.yml");
        let before = "statuses: [todo, review, done] # keep\r\nnext: {columns: [todo], extra: keep}\r\nboards: [{id: main, path: tasks}]";
        std::fs::write(&path, before).unwrap();
        let app = router(dir.clone(), 4280, false);
        let board = || async {
            let response = app
                .clone()
                .oneshot(write(Method::GET, "/api/boards/main", ""))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            serde_json::from_slice::<serde_json::Value>(&body).unwrap()
        };
        let save = |version: &str, columns: serde_json::Value, status: serde_json::Value| {
            let body =
                serde_json::json!({ "version": version, "columns": columns, "status": status });
            write(Method::PUT, "/api/settings/agent-queue", &body.to_string())
        };
        let first = board().await;
        assert_eq!(
            first["agent_queue"],
            serde_json::json!({"columns": ["todo"], "status": null, "respect_blocked_by": true})
        );
        let version = first["config_version"].as_str().unwrap();
        for (columns, status) in [
            (serde_json::json!(["missing"]), serde_json::json!("review")),
            (
                serde_json::json!(["todo", "todo"]),
                serde_json::json!("review"),
            ),
            (serde_json::json!(["todo"]), serde_json::json!("missing")),
        ] {
            let res = app
                .clone()
                .oneshot(save(version, columns, status))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        let body = serde_json::json!({
            "version": version, "columns": ["review", "todo"], "status": "done", "respect_blocked_by": false
        });
        let res = app
            .clone()
            .oneshot(write(
                Method::PUT,
                "/api/settings/agent-queue",
                &body.to_string(),
            ))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        let saved = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            saved,
            "statuses: [todo, review, done] # keep\r\nnext:\r\n  columns:\r\n    - review\r\n    - todo\r\n  extra: keep\r\nboards: [{id: main, path: tasks}]\r\nhandoff:\r\n  status: done\r\nrespect_blocked_by: false\r\n"
        );
        let current = board().await;
        assert_eq!(
            current["agent_queue"],
            serde_json::json!({"columns": ["review", "todo"], "status": "done", "respect_blocked_by": false})
        );

        let clear = |version| save(version, serde_json::Value::Null, serde_json::Value::Null);
        let res = app.clone().oneshot(clear(version)).await.unwrap();
        assert_eq!(res.status(), StatusCode::CONFLICT);
        for id in ["review", "done"] {
            let res = app
                .clone()
                .oneshot(write(Method::DELETE, &format!("/api/statuses/{id}"), ""))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::CONFLICT);
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
        let version = current["config_version"].as_str().unwrap();
        let res = app.clone().oneshot(clear(version)).await.unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            board().await["agent_queue"],
            serde_json::json!({"columns": null, "status": null, "respect_blocked_by": false})
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap().as_bytes(),
            b"statuses: [todo, review, done] # keep\r\nnext:\r\n  extra: keep\r\nboards: [{id: main, path: tasks}]\r\nhandoff: {}\r\nrespect_blocked_by: false\r\n");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn project_name_api_updates_the_label_and_preserves_config() {
        let dir = std::env::temp_dir().join(format!(
            "tasklode-server-project-name-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(dir.join(".tasklode")).unwrap();
        let path = dir.join(".tasklode/config.yml");
        let before = "statuses: [todo] # keep\r\nextra: untouched\r\nboards: []\r\n";
        std::fs::write(&path, before).unwrap();
        let app = router(dir.clone(), 4280, false);
        for (name, expected) in [
            ("\tNorth".to_owned(), StatusCode::BAD_REQUEST),
            ("North\u{2028}Garden".to_owned(), StatusCode::BAD_REQUEST),
            ("x".repeat(61), StatusCode::BAD_REQUEST),
            ("  North # Garden  ".to_owned(), StatusCode::NO_CONTENT),
        ] {
            let body = serde_json::json!({ "name": name }).to_string();
            let res = app
                .clone()
                .oneshot(write(Method::PATCH, "/api/settings/name", &body))
                .await
                .unwrap();
            assert_eq!(res.status(), expected);
            if expected == StatusCode::BAD_REQUEST {
                assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
            }
        }
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            format!("{before}name: \"North # Garden\"\r\n")
        );
        let boards = || async {
            let req = Request::get("/api/boards")
                .header(header::HOST, "127.0.0.1:4280")
                .body(Body::empty())
                .unwrap();
            let res = app.clone().oneshot(req).await.unwrap();
            let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
            serde_json::from_slice::<serde_json::Value>(&body).unwrap()
        };
        let named = boards().await;
        assert_eq!(named["project_name"], "North # Garden");
        assert_eq!(named["configured_name"], "North # Garden");
        let res = app
            .clone()
            .oneshot(write(
                Method::PATCH,
                "/api/settings/name",
                r#"{"name":" "}"#,
            ))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        let cleared = boards().await;
        assert!(cleared["configured_name"].is_null());
        assert_eq!(cleared["project_name"], cleared["folder_name"]);
        assert_eq!(
            cleared["folder_name"],
            dir.file_name().unwrap().to_str().unwrap()
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn board_settings_routes_validate_and_return_updated_metadata() {
        let dir = std::env::temp_dir().join(format!(
            "tasklode-server-board-settings-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(dir.join(".tasklode")).unwrap();
        let config_path = dir.join(".tasklode/config.yml");
        let before = "statuses: [todo]\npriorities: [high]\nboards: [{id: main, path: tasks}]\n";
        std::fs::write(&config_path, before).unwrap();
        let app = router(dir.clone(), 4280, false);
        for (method, path, body, expected) in [
            (
                Method::PATCH,
                "/api/settings/id-prefix",
                r#"{"id_prefix":"bad"}"#,
                StatusCode::BAD_REQUEST,
            ),
            (
                Method::POST,
                "/api/priorities",
                r##"{"name":"new","color":"#bad"}"##,
                StatusCode::BAD_REQUEST,
            ),
        ] {
            assert_eq!(
                app.clone()
                    .oneshot(write(method, path, body))
                    .await
                    .unwrap()
                    .status(),
                expected
            );
        }
        assert_eq!(std::fs::read_to_string(&config_path).unwrap(), before);
        for (method, path, body, expected) in [
            (
                Method::PATCH,
                "/api/settings/id-prefix",
                r#"{"id_prefix":"NOTE"}"#,
                StatusCode::NO_CONTENT,
            ),
            (
                Method::POST,
                "/api/priorities",
                r##"{"name":"..","color":"#abcdef","animate":true}"##,
                StatusCode::CREATED,
            ),
            (
                Method::POST,
                "/api/priorities/move?id=..",
                r#"{"direction":"left"}"#,
                StatusCode::NO_CONTENT,
            ),
            (
                Method::PATCH,
                "/api/priorities?id=..",
                r#"{"name":"urgent"}"#,
                StatusCode::NO_CONTENT,
            ),
            (
                Method::PATCH,
                "/api/priorities?id=high",
                r#"{"name":"high","animate":false}"#,
                StatusCode::NO_CONTENT,
            ),
            (
                Method::PATCH,
                "/api/priorities?id=high",
                r#"{"name":"high","color":"blue"}"#,
                StatusCode::NO_CONTENT,
            ),
            (
                Method::PATCH,
                "/api/priorities?id=urgent",
                r#"{"name":"urgent","animate":null}"#,
                StatusCode::NO_CONTENT,
            ),
        ] {
            assert_eq!(
                app.clone()
                    .oneshot(write(method, path, body))
                    .await
                    .unwrap()
                    .status(),
                expected
            );
        }
        let response = app
            .clone()
            .oneshot(write(Method::GET, "/api/boards/main", ""))
            .await
            .unwrap();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let board: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(board["id_prefix"], "NOTE");
        assert_eq!(board["priorities"], serde_json::json!(["urgent", "high"]));
        assert_eq!(board["priority_colors"]["urgent"], "#abcdef");
        assert!(board["priority_animations"].get("urgent").is_none());
        assert_eq!(board["priority_animations"]["high"], false);
        assert_eq!(
            board["priority_defaults"]["high"],
            serde_json::json!({"color": "yellow", "animate": true})
        );
        let response = app
            .clone()
            .oneshot(write(Method::GET, "/api/about", ""))
            .await
            .unwrap();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let about: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(about["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(
            about["path"],
            dir.canonicalize().unwrap().display().to_string()
        );
        assert_eq!(about["read_only"], false);
        assert_eq!(
            app.oneshot(write(Method::DELETE, "/api/priorities?id=urgent", ""))
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn areas_api_reads_and_edits_the_selected_board_list() {
        let dir = std::env::temp_dir().join(format!(
            "tasklode-server-scoped-areas-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(dir.join(".tasklode")).unwrap();
        std::fs::write(dir.join(".tasklode/config.yml"),
            "statuses: [todo]\nareas: [Shared]\nboards:\n  - id: main\n    path: main\n  - id: local\n    path: local\n    areas: []\n",
        ).unwrap();
        let app = router(dir.clone(), 4280, false);
        let request = |method, path, body| app.clone().oneshot(write(method, path, body));
        let response = request(
            Method::POST,
            "/api/areas?board=local",
            r#"{"name":"Local"}"#,
        )
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        for (board, expected) in [("main", "Shared"), ("local", "Local")] {
            let response = app
                .clone()
                .oneshot(write(Method::GET, &format!("/api/boards/{board}"), ""))
                .await
                .unwrap();
            let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let board: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(board["areas"], serde_json::json!([expected]));
        }
        std::fs::remove_dir_all(dir).unwrap();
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
            "version": details.card.version,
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
        assert_ne!(after["version"], details.card.version);
        let res = app
            .clone()
            .oneshot(write(Method::GET, path, ""))
            .await
            .unwrap();
        assert_eq!(to_bytes(res.into_body(), usize::MAX).await.unwrap(), body);

        let notes_path = format!("{path}/notes");
        let note =
            serde_json::json!({ "version": after["version"], "text": "Test note" }).to_string();
        let res = app
            .clone()
            .oneshot(write(Method::POST, &notes_path, &note))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        let noted: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_ne!(noted["version"], after["version"]);
        assert!(
            noted["body"]
                .as_str()
                .unwrap()
                .ends_with(" @me: Test note\n")
        );
        let saved = std::fs::read_to_string(&file).unwrap();
        let res = app
            .oneshot(write(Method::POST, &notes_path, &note))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CONFLICT);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), saved);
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

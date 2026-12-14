use std::path::PathBuf;

use axum::{
    Json,
    extract::{Extension, Query},
    http::StatusCode,
    response::Response,
};
use serde::Deserialize;
use tasklode_core::{AgentQueue, BoardChange, Config, WriteError};

use crate::{App, Move, written};

pub(super) async fn boards(Extension(app): Extension<App>) -> Response {
    written(
        Config::board_settings(&app.root).map(|settings| {
            Json(serde_json::json!({
                "version": settings.version,
                "boards": settings.boards,
                "default_board": settings.default_board,
                "read_only": app.read_only,
            }))
        }),
        StatusCode::OK,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NewBoard {
    id: String,
    path: PathBuf,
    version: String,
}

pub(super) async fn add_board(
    Extension(app): Extension<App>,
    Json(new): Json<NewBoard>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::change_board(
            &app.root,
            &new.version,
            BoardChange::Add {
                id: &new.id,
                path: &new.path,
            },
        ),
        StatusCode::CREATED,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateBoard {
    id: String,
    replacement: Option<String>,
    path: Option<PathBuf>,
    version: String,
}

pub(super) async fn update_board(
    Extension(app): Extension<App>,
    Json(update): Json<UpdateBoard>,
) -> Response {
    let id = &update.id;
    let change = match (update.replacement.as_deref(), update.path.as_deref()) {
        (Some(replacement), None) => BoardChange::Rename { id, replacement },
        (None, Some(path)) => BoardChange::SetPath { id, path },
        _ => {
            return written(
                Err::<(), _>(WriteError::Invalid(
                    "supply a board ID or folder change".into(),
                )),
                StatusCode::NO_CONTENT,
            );
        }
    };
    let _guard = app.writer.lock().await;
    written(
        Config::change_board(&app.root, &update.version, change),
        StatusCode::NO_CONTENT,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RemoveBoard {
    id: String,
    version: String,
}

pub(super) async fn remove_board(
    Extension(app): Extension<App>,
    Json(remove): Json<RemoveBoard>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::change_board(
            &app.root,
            &remove.version,
            BoardChange::Remove { id: &remove.id },
        ),
        StatusCode::NO_CONTENT,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NewPriority {
    name: String,
    color: Option<String>,
    animate: Option<bool>,
}

pub(super) async fn add_priority(
    Extension(app): Extension<App>,
    Json(new): Json<NewPriority>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::add_priority(&app.root, &new.name, new.color.as_deref(), new.animate),
        StatusCode::CREATED,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PriorityChange {
    name: String,
    #[serde(default, deserialize_with = "present_value")]
    color: Option<Option<String>>,
    #[serde(default, deserialize_with = "present_value")]
    animate: Option<Option<bool>>,
}

fn present_value<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
pub(super) struct PriorityId {
    id: String,
}

pub(super) async fn rename_priority(
    Extension(app): Extension<App>,
    Query(priority): Query<PriorityId>,
    Json(change): Json<PriorityChange>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::rename_priority(
            &app.root,
            &priority.id,
            &change.name,
            change.color.as_ref().map(|value| value.as_deref()),
            change.animate,
        ),
        StatusCode::NO_CONTENT,
    )
}

#[derive(Deserialize)]
pub(super) struct Remove {
    id: String,
    #[serde(default)]
    clear: bool,
}

pub(super) async fn remove_priority(
    Extension(app): Extension<App>,
    Query(query): Query<Remove>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::remove_priority(&app.root, &query.id, query.clear),
        StatusCode::NO_CONTENT,
    )
}

pub(super) async fn move_priority(
    Extension(app): Extension<App>,
    Query(priority): Query<PriorityId>,
    Json(movement): Json<Move>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::move_priority(&app.root, &priority.id, movement.direction),
        StatusCode::NO_CONTENT,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IdPrefix {
    id_prefix: String,
}

pub(super) async fn set_id_prefix(
    Extension(app): Extension<App>,
    Json(prefix): Json<IdPrefix>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::set_id_prefix(&app.root, &prefix.id_prefix),
        StatusCode::NO_CONTENT,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AgentQueueChange {
    version: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    columns: Option<Vec<String>>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    status: Option<String>,
    respect_blocked_by: Option<bool>,
}

pub(super) async fn set_agent_queue(
    Extension(app): Extension<App>,
    Json(change): Json<AgentQueueChange>,
) -> Response {
    let _guard = app.writer.lock().await;
    let queue = AgentQueue {
        columns: change.columns,
        status: change.status,
        respect_blocked_by: change.respect_blocked_by.unwrap_or_else(|| {
            Config::load(&app.root).map_or(true, |config| config.agent_queue.respect_blocked_by)
        }),
    };
    written(
        Config::set_agent_queue(&app.root, &change.version, &queue),
        StatusCode::NO_CONTENT,
    )
}

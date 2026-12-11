use std::path::PathBuf;

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::Response,
};
use serde::Deserialize;
use tasklode_core::{BoardChange, Config};

use crate::{App, Move, written};

pub(super) async fn boards(State(app): State<App>) -> Response {
    written(
        Config::board_settings(&app.root).map(|settings| {
            Json(serde_json::json!({
                "version": settings.version,
                "boards": settings.boards,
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

pub(super) async fn add_board(State(app): State<App>, Json(new): Json<NewBoard>) -> Response {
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
pub(super) struct RenameBoard {
    id: String,
    replacement: String,
    version: String,
}

pub(super) async fn rename_board(
    State(app): State<App>,
    Json(change): Json<RenameBoard>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::change_board(
            &app.root,
            &change.version,
            BoardChange::Rename {
                id: &change.id,
                replacement: &change.replacement,
            },
        ),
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
    State(app): State<App>,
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

pub(super) async fn add_priority(State(app): State<App>, Json(new): Json<NewPriority>) -> Response {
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
    #[serde(default, deserialize_with = "present_color")]
    color: Option<Option<String>>,
    animate: Option<bool>,
}

fn present_color<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
pub(super) struct PriorityId {
    id: String,
}

pub(super) async fn rename_priority(
    State(app): State<App>,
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
    State(app): State<App>,
    Query(query): Query<Remove>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::remove_priority(&app.root, &query.id, query.clear),
        StatusCode::NO_CONTENT,
    )
}

pub(super) async fn move_priority(
    State(app): State<App>,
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
    State(app): State<App>,
    Json(prefix): Json<IdPrefix>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::set_id_prefix(&app.root, &prefix.id_prefix),
        StatusCode::NO_CONTENT,
    )
}

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::Response,
};
use serde::Deserialize;
use tasklode_core::Config;

use crate::{App, Move, written};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NewPriority {
    name: String,
    color: Option<String>,
}

pub(super) async fn add_priority(State(app): State<App>, Json(new): Json<NewPriority>) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::add_priority(&app.root, &new.name, new.color.as_deref()),
        StatusCode::CREATED,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PriorityChange {
    name: String,
    #[serde(default, deserialize_with = "present_color")]
    color: Option<Option<String>>,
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

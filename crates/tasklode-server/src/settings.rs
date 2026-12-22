use std::path::PathBuf;

use axum::{
    Json,
    extract::{Extension, Query},
    http::StatusCode,
    response::Response,
};
use serde::Deserialize;
use tasklode_core::{
    AgentQueue, BoardChange, Config, ImportFormat, Setup, SetupSource, WriteError,
};

use crate::{App, Move, SettingsScope, written};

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
pub(super) struct BoardImport {
    path: PathBuf,
    id: Option<String>,
    format: Option<ImportFormat>,
    mark_migrated: bool,
    version: String,
    source_version: Option<String>,
}

pub(super) async fn import_board(
    Extension(app): Extension<App>,
    Json(input): Json<BoardImport>,
) -> Response {
    let _guard = app.writer.lock().await;
    let importing = input.source_version.is_some();
    let result = (|| {
        if Config::board_settings(&app.root)?.version != input.version {
            return Err(WriteError::Conflict(app.root.join(".tasklode/config.yml")));
        }
        let format = input
            .format
            .or_else(|| {
                match input
                    .path
                    .extension()?
                    .to_str()?
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "md" | "markdown" => Some(ImportFormat::Gfm),
                    "csv" => Some(ImportFormat::Csv),
                    "yaml" | "yml" => Some(ImportFormat::Yaml),
                    "txt" => Some(ImportFormat::TodoTxt),
                    "json" => Some(ImportFormat::Github),
                    _ => None,
                }
            })
            .ok_or_else(|| WriteError::Invalid("choose an import format".into()))?;
        let id = input.id.filter(|id| !id.is_empty()).unwrap_or_else(|| {
            Setup::board_name(&input.path.file_stem().unwrap_or_default().to_string_lossy())
        });
        let folder = PathBuf::from(".tasklode/boards").join(&id);
        let (source, source_version) = Setup::read_import_source(&app.root, &input.path, format)?;
        if input
            .source_version
            .is_some_and(|expected| source_version != expected)
        {
            return Err(WriteError::Conflict(input.path));
        }
        let mut plan = Setup::plan_board_add(
            &app.root,
            &id,
            &folder,
            SetupSource::Collection(&source, format),
        )?;
        let report = &plan.imports[0];
        let count = report.columns.values().sum();
        if count == 0 {
            return Err(WriteError::Invalid(
                "no tasks can be imported from the selected source".into(),
            ));
        }
        let preview = serde_json::json!({
            "id": id, "format": format, "source_version": source_version,
            "columns": report.columns, "skipped": report.skipped.len(),
            "problems": report.problems.len(), "warnings": report.warnings,
        });
        if importing {
            if input.mark_migrated {
                plan.mark_migrated(&input.path, &source, format, &folder, count)?;
            }
            plan.apply(&app.root)?;
        }
        Ok(Json(preview))
    })();
    written(
        result,
        if importing {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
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
    Query(scope): Query<SettingsScope>,
    Json(new): Json<NewPriority>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::add_priority(
            &app.root,
            scope.board.as_deref(),
            &new.name,
            new.color.as_deref(),
            new.animate,
        ),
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
    board: Option<String>,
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
            priority.board.as_deref(),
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
    board: Option<String>,
    #[serde(default)]
    clear: bool,
}

pub(super) async fn remove_priority(
    Extension(app): Extension<App>,
    Query(query): Query<Remove>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::remove_priority(&app.root, query.board.as_deref(), &query.id, query.clear),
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
        Config::move_priority(
            &app.root,
            priority.board.as_deref(),
            &priority.id,
            movement.direction,
        ),
        StatusCode::NO_CONTENT,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProjectName {
    name: String,
}

pub(super) async fn set_project_name(
    Extension(app): Extension<App>,
    Json(project): Json<ProjectName>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::set_project_name(&app.root, &project.name),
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
    Query(scope): Query<SettingsScope>,
    Json(change): Json<AgentQueueChange>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        (|| {
            let config = Config::load(&app.root).map_err(WriteError::File)?;
            let options = scope
                .board
                .as_deref()
                .map(|id| config.board_options(id))
                .transpose()?
                .unwrap_or(&config.defaults);
            let queue = AgentQueue {
                columns: change.columns,
                status: change.status,
                respect_blocked_by: change
                    .respect_blocked_by
                    .unwrap_or(options.agent_queue.respect_blocked_by),
            };
            Config::set_agent_queue(&app.root, &change.version, scope.board.as_deref(), &queue)
        })(),
        StatusCode::NO_CONTENT,
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BoardOverride {
    version: String,
    board: String,
    group: String,
    customize: bool,
}

pub(super) async fn set_board_override(
    Extension(app): Extension<App>,
    Json(change): Json<BoardOverride>,
) -> Response {
    let _guard = app.writer.lock().await;
    written(
        Config::set_board_override(
            &app.root,
            &change.version,
            &change.board,
            &change.group,
            change.customize,
        ),
        StatusCode::NO_CONTENT,
    )
}

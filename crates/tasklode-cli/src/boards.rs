use std::path::Path;

use serde_json::json;
use tasklode_core::{BoardChange, Config, WriteError};

use crate::args::BoardCommand;
use crate::output::{emit, single_line};

pub fn run(root: &Path, command: BoardCommand, json: bool) -> Result<(), WriteError> {
    let config = Config::load(root).map_err(WriteError::File)?;
    let (change, preview, message, result) = match &command {
        BoardCommand::List => {
            let rows: Vec<_> = config
                .boards
                .iter()
                .map(|board| {
                    let folder = board.path.to_string_lossy().replace('\\', "/");
                    let open = config.open_task_count(root, board);
                    (&board.id, folder, open)
                })
                .collect();
            if json {
                return emit(serde_json::Value::Array(rows.iter().map(|(id, folder, open)| {
                    json!({ "id": id, "folder": folder, "open_task_count": open })
                }).collect()));
            }
            emit("ID\tFOLDER\tOPEN")?;
            for (id, folder, open) in rows {
                emit(format!(
                    "{}\t{}\t{open}",
                    single_line(id),
                    single_line(&folder)
                ))?;
            }
            return Ok(());
        }
        BoardCommand::Add {
            id,
            folder,
            import,
            format,
            preview,
        } => {
            crate::setup::add_board(
                root,
                id,
                folder,
                import.as_deref(),
                format.as_deref().map(crate::import_format),
                preview.dry_run,
            )?;
            let folder = folder.to_string_lossy().replace('\\', "/");
            let result = json!({ "id": id, "folder": folder });
            return if preview.dry_run {
                report(json, true, &format!("Add board {id} in {folder}"), result)
            } else if json {
                emit(result)
            } else {
                emit(single_line(&format!("Added board {id}")))
            };
        }
        BoardCommand::Rename {
            old,
            new,
            move_folder,
            preview,
        } => (
            if *move_folder {
                BoardChange::RenameFolder {
                    id: old,
                    replacement: new,
                }
            } else {
                BoardChange::Rename {
                    id: old,
                    replacement: new,
                }
            },
            preview,
            format!(
                "Rename board {old} to {new}{}",
                if *move_folder {
                    " and rename its folder"
                } else {
                    ""
                }
            ),
            json!({ "id": new, "old_id": old, "move_folder": move_folder }),
        ),
        BoardCommand::Move { id, path, preview } => {
            let folder = path.to_string_lossy().replace('\\', "/");
            (
                BoardChange::Move { id, path },
                preview,
                format!("Move board {id} to {folder}"),
                json!({ "id": id, "folder": folder }),
            )
        }
        BoardCommand::Remove {
            id,
            delete_files,
            preview,
        } => (
            if *delete_files {
                BoardChange::Delete { id }
            } else {
                BoardChange::Remove { id }
            },
            preview,
            format!(
                "Remove board {id}{}",
                if *delete_files {
                    " and delete its folder"
                } else {
                    ""
                }
            ),
            json!({ "id": id, "delete_files": delete_files }),
        ),
        BoardCommand::Default { id, preview } => (
            BoardChange::Default { id },
            preview,
            format!("Make {id} the default board"),
            json!({ "id": id }),
        ),
    };
    config.edit_board(root, change, preview.dry_run)?;
    report(json, preview.dry_run, &message, result)
}

fn report(
    json: bool,
    dry_run: bool,
    message: &str,
    mut result: serde_json::Value,
) -> Result<(), WriteError> {
    if json {
        result["dry_run"] = dry_run.into();
        emit(result)
    } else {
        let prefix = if dry_run { "Dry run: " } else { "" };
        emit(single_line(&format!("{prefix}{message}")))
    }
}

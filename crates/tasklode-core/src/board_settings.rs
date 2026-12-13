use std::fs;
use std::path::Path;

use saphyr::{Scalar, Yaml, YamlEmitter};
use serde::Serialize;

use crate::board::{Config, resolve_board_path};
use crate::edit::{read_mapping, yaml_key};
use crate::fingerprint::version;
use crate::init::resolve_new_board_folder;
use crate::settings::{
    WriteError, parse_settings, read_settings, replace_setting, settings_error, write_if_unchanged,
};

const CONFIG: &str = ".tasklode/config.yml";

#[derive(Serialize)]
pub struct BoardSettings {
    pub version: String,
    pub boards: Vec<BoardUsage>,
    pub default_board: Option<String>,
}

#[derive(Serialize)]
pub struct BoardUsage {
    pub id: String,
    pub path: String,
    pub task_count: usize,
}

pub enum BoardChange<'a> {
    Add { id: &'a str, path: &'a Path },
    Rename { id: &'a str, replacement: &'a str },
    SetPath { id: &'a str, path: &'a Path },
    Remove { id: &'a str },
}

impl Config {
    pub fn board_settings(root: &Path) -> Result<BoardSettings, WriteError> {
        let path = root.join(CONFIG);
        let text = read_settings(&path)?;
        let config = parse_settings(root, &path, &text)?;
        Ok(BoardSettings {
            version: version(text.as_bytes()),
            default_board: config.default_board_id().map(str::to_owned),
            boards: config
                .boards
                .iter()
                .map(|board| BoardUsage {
                    id: board.id.clone(),
                    path: board.path.to_string_lossy().into(),
                    task_count: config.read_board(root, board).0.len(),
                })
                .collect(),
        })
    }

    pub fn change_board(
        root: &Path,
        expected: &str,
        change: BoardChange<'_>,
    ) -> Result<(), WriteError> {
        resolve_board_path(root, "settings", Path::new(".tasklode"))
            .map_err(WriteError::Invalid)?;
        let path = root.join(CONFIG);
        let text = read_settings(&path)?;
        if version(text.as_bytes()) != expected {
            return Err(WriteError::Conflict(path));
        }

        let config = parse_settings(root, &path, &text)?;
        let mut yaml = read_mapping(&text).map_err(|error| settings_error(&path, &error))?;
        let Some(Yaml::Sequence(boards)) = yaml.get_mut(&yaml_key("boards")) else {
            return Err(WriteError::File("expected a boards list".into()));
        };
        let mut folder = None;
        match change {
            BoardChange::Add {
                id,
                path: board_path,
            } => {
                available_id(&config, id)?;
                folder = Some(resolve_new_board_folder(root, id, board_path)?);
                boards.push(Yaml::Mapping(
                    [
                        (yaml_key("id"), yaml_key(id)),
                        (
                            yaml_key("path"),
                            yaml_key(board_path.to_str().ok_or_else(|| {
                                WriteError::Invalid("board folder must be UTF-8".into())
                            })?),
                        ),
                    ]
                    .into_iter()
                    .collect(),
                ));
            }
            BoardChange::Rename { id, replacement } => {
                let index = config.board_index(id)?;
                if id == replacement {
                    return Ok(());
                }
                available_id(&config, replacement)?;
                let Yaml::Mapping(board) = &mut boards[index] else {
                    return Err(WriteError::File("expected a board mapping".into()));
                };
                board.insert(
                    yaml_key("id"),
                    Yaml::Value(Scalar::String(replacement.into())),
                );
            }
            BoardChange::SetPath {
                id,
                path: board_path,
            } => {
                let index = config.board_index(id)?;
                if config.boards[index].path == board_path {
                    return Ok(());
                }
                folder = Some(resolve_new_board_folder(root, id, board_path)?);
                let Yaml::Mapping(board) = &mut boards[index] else {
                    return Err(WriteError::File("expected a board mapping".into()));
                };
                board.insert(
                    yaml_key("path"),
                    yaml_key(
                        board_path.to_str().ok_or_else(|| {
                            WriteError::Invalid("board folder must be UTF-8".into())
                        })?,
                    ),
                );
            }
            BoardChange::Remove { id } => {
                boards.remove(config.board_index(id)?);
            }
        }

        let mut rendered = String::new();
        let list = Yaml::Sequence(std::mem::take(boards));
        YamlEmitter::new(&mut rendered)
            .dump(&list)
            .map_err(|error| settings_error(&path, &error))?;
        let body = rendered.strip_prefix("---\n").unwrap_or(&rendered);
        let value = if body == "[]" {
            body.to_owned()
        } else {
            body.split('\n').map(|line| format!("\n  {line}")).collect()
        };
        let new = replace_setting(&path, &text, "boards", &value)?;
        let edited = read_mapping(&new).map_err(|error| settings_error(&path, &error))?;
        if edited.get(&yaml_key("boards")) != Some(&list) {
            return Err(WriteError::Refused(
                "board settings would change unexpectedly".into(),
            ));
        }
        parse_settings(root, &path, &new)?;

        if let Some(folder) = folder {
            fs::create_dir_all(&folder).map_err(|error| {
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::NotADirectory
                ) {
                    WriteError::Invalid("board path must be a folder".into())
                } else {
                    settings_error(&folder, &error)
                }
            })?;
        }
        // Publish the board only after its folder exists. An empty folder is
        // safe to reuse if the config changes before the write.
        write_if_unchanged(&path, &text, &new)
    }

    fn board_index(&self, id: &str) -> Result<usize, WriteError> {
        let mut matches = self
            .boards
            .iter()
            .enumerate()
            .filter(|(_, board)| board.id == id);
        let (index, _) = matches
            .next()
            .ok_or_else(|| WriteError::NotFound(format!("no board `{id}`")))?;
        if matches.next().is_some() {
            return Err(WriteError::Refused(format!("board `{id}` is listed twice")));
        }
        Ok(index)
    }
}

fn available_id(config: &Config, id: &str) -> Result<(), WriteError> {
    if id.len() > 60
        || !id.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err(WriteError::Invalid(
            "board ID must start with a letter or digit and use at most 60 letters, digits, hyphens or underscores".into(),
        ));
    }
    if config.boards.iter().any(|board| board.id == id) {
        return Err(WriteError::Invalid(format!("board `{id}` already exists")));
    }
    Ok(())
}

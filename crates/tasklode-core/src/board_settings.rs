use std::fs;
use std::path::{Path, PathBuf};

use saphyr::{Scalar, Yaml, YamlEmitter};
use serde::Serialize;

use crate::board::{AgentQueue, Config, resolve_board_path};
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
    pub fn set_agent_queue(
        root: &Path,
        expected: &str,
        queue: &AgentQueue,
    ) -> Result<(), WriteError> {
        resolve_board_path(root, "settings", Path::new(".tasklode"))
            .map_err(WriteError::Invalid)?;
        let path = root.join(CONFIG);
        let text = read_settings(&path)?;
        if version(text.as_bytes()) != expected {
            return Err(WriteError::Conflict(path));
        }
        let config = parse_settings(root, &path, &text)?;
        queue
            .validate(&config.statuses)
            .map_err(WriteError::Invalid)?;
        let mut new = text.clone();
        if queue.columns != config.agent_queue.columns {
            let columns = queue
                .columns
                .as_ref()
                .map(|ids| Yaml::Sequence(ids.iter().map(|id| yaml_key(id)).collect()));
            new = replace_queue_setting(&path, &new, "next", "columns", columns)?;
        }
        if queue.status != config.agent_queue.status {
            let status = queue.status.as_deref().map(yaml_key);
            new = replace_queue_setting(&path, &new, "handoff", "status", status)?;
        }
        if queue.respect_blocked_by != config.agent_queue.respect_blocked_by {
            new = crate::settings::replace_setting(
                &path,
                &new,
                "respect_blocked_by",
                &queue.respect_blocked_by.to_string(),
            )?;
        }
        if new == text {
            return Ok(());
        }
        if &parse_settings(root, &path, &new)?.agent_queue != queue {
            return Err(WriteError::Refused(
                "agent queue settings would change unexpectedly".into(),
            ));
        }
        write_if_unchanged(&path, &text, &new)
    }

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
                boards.push(board_entry(id, board_path)?);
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

        let new = replace_node(
            &path,
            &text,
            "boards",
            Yaml::Sequence(std::mem::take(boards)),
        )?;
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

pub(crate) fn replace_queue_setting<'a>(
    path: &Path,
    text: &'a str,
    section: &'a str,
    key: &'a str,
    value: Option<Yaml<'a>>,
) -> Result<String, WriteError> {
    let yaml = read_mapping(text).map_err(|error| settings_error(path, &error))?;
    let existing = yaml.get(&yaml_key(section));
    let mut mapping = existing
        .and_then(Yaml::as_mapping)
        .cloned()
        .unwrap_or_default();
    let key = yaml_key(key);
    if let Some(value) = value {
        if let Some(existing) = mapping.get_mut(&key) {
            *existing = value;
        } else {
            mapping.insert(key, value);
        }
    } else {
        mapping.remove(&key);
    }
    if existing.is_none() && !text.ends_with('\n') {
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        return replace_node(
            path,
            &format!("{text}{eol}"),
            section,
            Yaml::Mapping(mapping),
        );
    }
    replace_node(path, text, section, Yaml::Mapping(mapping))
}

pub(crate) fn replace_node(
    path: &Path,
    text: &str,
    key: &str,
    node: Yaml,
) -> Result<String, WriteError> {
    let mut rendered = String::new();
    YamlEmitter::new(&mut rendered)
        .dump(&node)
        .map_err(|error| settings_error(path, &error))?;
    let body = rendered.strip_prefix("---\n").unwrap_or(&rendered);
    let value = if matches!(body, "[]" | "{}") {
        body.to_owned()
    } else {
        body.split('\n').map(|line| format!("\n  {line}")).collect()
    };
    let new = replace_setting(path, text, key, &value)?;
    let edited = read_mapping(&new).map_err(|error| settings_error(path, &error))?;
    if edited.get(&yaml_key(key)) != Some(&node) {
        return Err(WriteError::Refused(format!(
            "`{key}` would change unexpectedly"
        )));
    }
    drop(edited);
    Ok(new)
}

pub(crate) fn append_board(
    path: &Path,
    text: &str,
    id: &str,
    folder: &Path,
) -> Result<String, WriteError> {
    // Config is shared across systems, so always store `/` separators.
    let folder = PathBuf::from(
        folder
            .to_str()
            .ok_or_else(|| WriteError::Invalid("board folder must be UTF-8".into()))?
            .replace('\\', "/"),
    );
    let folder = folder.as_path();
    let mut before = read_mapping(text).map_err(|error| settings_error(path, &error))?;
    let Some(Yaml::Sequence(boards)) = before.get_mut(&yaml_key("boards")) else {
        return Err(WriteError::Invalid("expected a boards list".into()));
    };
    let entry = board_entry(id, folder)?;
    if let Some((indent, body, entries)) = crate::edit::block_list_entries(text, "boards")
        && entries.len() == boards.len()
    {
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let offset = body.end;
        let prefix = if text[..offset].ends_with('\n') {
            ""
        } else {
            eol
        };
        let line = format!(
            "{prefix}{:indent$}- id: {}{eol}{:indent$}  path: {}{eol}",
            "",
            crate::settings::quote(id),
            "",
            crate::settings::quote(folder.to_str().unwrap())
        );
        let mut updated = text.to_owned();
        updated.insert_str(offset, &line);
        boards.push(entry);
        let after = read_mapping(&updated).map_err(|error| settings_error(path, &error))?;
        if after != before {
            return Err(WriteError::Refused(
                "appending the board would change existing settings".into(),
            ));
        }
        drop(after);
        return Ok(updated);
    }
    boards.push(entry);
    replace_node(path, text, "boards", Yaml::Sequence(std::mem::take(boards)))
}

pub(crate) fn board_entry<'a>(id: &'a str, path: &'a Path) -> Result<Yaml<'a>, WriteError> {
    let path = path
        .to_str()
        .ok_or_else(|| WriteError::Invalid("board folder must be UTF-8".into()))?;
    Ok(Yaml::Mapping(
        [
            (yaml_key("id"), yaml_key(id)),
            (yaml_key("path"), yaml_key(path)),
        ]
        .into_iter()
        .collect(),
    ))
}

pub(crate) fn validate_board_id(id: &str) -> Result<(), WriteError> {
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
    Ok(())
}

pub(crate) fn available_id(config: &Config, id: &str) -> Result<(), WriteError> {
    validate_board_id(id)?;
    if config.boards.iter().any(|board| board.id == id) {
        return Err(WriteError::Invalid(format!("board `{id}` already exists")));
    }
    Ok(())
}

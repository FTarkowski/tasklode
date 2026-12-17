use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use saphyr::{LoadableYamlNode, MarkedYaml, SafelyIndex, Yaml, YamlEmitter};
use serde::Serialize;

use crate::board::{AgentQueue, BoardDef, BoardOptions, Config, resolve_board_path};
use crate::edit::{self, Edit, block_list_entries, read_mapping, yaml_key};
use crate::fingerprint::version;
use crate::init::resolve_new_board_folder;
use crate::settings::{
    WriteError, parse_settings, quote, read_settings, replace_setting, settings_error,
    write_changes, write_if_unchanged,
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
    RenameFolder { id: &'a str, replacement: &'a str },
    Move { id: &'a str, path: &'a Path },
    Delete { id: &'a str },
    Default { id: &'a str },
    SetPath { id: &'a str, path: &'a Path },
    Remove { id: &'a str },
}

impl Config {
    pub(crate) fn setting_scope(
        &self,
        board: Option<&str>,
        key: &str,
    ) -> Result<Option<usize>, WriteError> {
        Ok(board
            .map(|id| self.board_index(id))
            .transpose()?
            .filter(|&index| self.boards[index].overrides(key)))
    }

    pub(crate) fn options_for_scope(&self, scope: Option<usize>) -> &BoardOptions {
        scope.map_or(&self.defaults, |index| self.effective(&self.boards[index]))
    }

    pub(crate) fn boards_using<'a>(
        &'a self,
        scope: Option<usize>,
        key: &'a str,
    ) -> impl Iterator<Item = &'a BoardDef> {
        self.boards
            .iter()
            .enumerate()
            .filter_map(move |(index, board)| {
                scope
                    .map_or_else(|| !board.overrides(key), |selected| index == selected)
                    .then_some(board)
            })
    }

    pub(crate) fn check_setting_task_scope(
        &self,
        root: &Path,
        scope: Option<usize>,
        key: &str,
        changes: &[(PathBuf, String, String)],
    ) -> Result<(), WriteError> {
        let affected: std::collections::HashSet<_> =
            changes.iter().map(|(path, _, _)| path).collect();
        if affected.is_empty() {
            return Ok(());
        }
        let included: std::collections::HashSet<_> = self
            .boards_using(scope, key)
            .map(std::ptr::from_ref)
            .collect();
        for board in self
            .boards
            .iter()
            .filter(|&board| !included.contains(&std::ptr::from_ref(board)))
        {
            for path in Self::board_markdown_paths(root, board).0 {
                let canonical = path
                    .canonicalize()
                    .map_err(|error| settings_error(&path, &error))?;
                if affected.contains(&canonical) {
                    return Err(WriteError::Refused(format!(
                        "{} also belongs to board `{}`, which uses another `{key}` list",
                        path.display(),
                        board.id
                    )));
                }
            }
        }
        Ok(())
    }

    pub fn set_agent_queue(
        root: &Path,
        expected: &str,
        board: Option<&str>,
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
        let options = board
            .map(|id| config.board_options(id))
            .transpose()?
            .unwrap_or(&config.defaults);
        queue
            .validate(&options.statuses)
            .map_err(WriteError::Invalid)?;
        let mut new = text.clone();
        if queue.columns != options.agent_queue.columns {
            let columns = queue
                .columns
                .as_ref()
                .map(|ids| Yaml::Sequence(ids.iter().map(|id| yaml_key(id)).collect()));
            new = edit_mapping_at(
                &path,
                &new,
                config.setting_scope(board, "next")?,
                |mapping| replace_queue_setting(&path, mapping, "next", "columns", columns),
            )?;
        }
        if queue.status != options.agent_queue.status {
            new = edit_mapping_at(
                &path,
                &new,
                config.setting_scope(board, "handoff")?,
                |mapping| {
                    replace_queue_setting(
                        &path,
                        mapping,
                        "handoff",
                        "status",
                        queue.status.as_deref().map(yaml_key),
                    )
                },
            )?;
        }
        if queue.respect_blocked_by != options.agent_queue.respect_blocked_by {
            new = replace_scoped_setting(
                &path,
                &new,
                config.setting_scope(board, "respect_blocked_by")?,
                "respect_blocked_by",
                Some(&queue.respect_blocked_by.to_string()),
            )?;
        }
        let parsed = parse_settings(root, &path, &new)?;
        let resolved = board
            .map(|id| parsed.board_options(id))
            .transpose()?
            .unwrap_or(&parsed.defaults);
        if &resolved.agent_queue != queue {
            return Err(WriteError::Refused(
                "agent queue settings would change unexpectedly".into(),
            ));
        }
        write_if_unchanged(&path, &text, &new)
    }

    pub fn set_board_override(
        root: &Path,
        expected: &str,
        board: &str,
        group: &str,
        customize: bool,
    ) -> Result<(), WriteError> {
        let keys: &[&str] = match group {
            "areas" => &["areas"],
            "columns" => &["statuses", "done_statuses"],
            "priorities" => &["priorities"],
            "agent_queue" => &["next", "handoff", "respect_blocked_by"],
            _ => {
                return Err(WriteError::Invalid(format!(
                    "unknown board settings group `{group}`"
                )));
            }
        };
        resolve_board_path(root, "settings", Path::new(".tasklode"))
            .map_err(WriteError::Invalid)?;
        let path = root.join(CONFIG);
        let text = read_settings(&path)?;
        if version(text.as_bytes()) != expected {
            return Err(WriteError::Conflict(path));
        }
        let config = parse_settings(root, &path, &text)?;
        let index = config.board_index(board)?;
        let defaults = read_mapping(&text).map_err(|error| settings_error(&path, &error))?;
        let options = config.effective(&config.boards[index]);
        let mut new = text.clone();
        for &key in keys {
            if config.boards[index].overrides(key) == customize {
                continue;
            }
            let node = customize.then(|| match key {
                "done_statuses" => Yaml::Sequence(
                    options
                        .done_statuses
                        .iter()
                        .map(|id| yaml_key(id))
                        .collect(),
                ),
                "respect_blocked_by" => Yaml::Value(saphyr::Scalar::Boolean(
                    options.agent_queue.respect_blocked_by,
                )),
                "next" => Yaml::Mapping(
                    options
                        .agent_queue
                        .columns
                        .as_ref()
                        .map(|ids| {
                            (
                                yaml_key("columns"),
                                Yaml::Sequence(ids.iter().map(|id| yaml_key(id)).collect()),
                            )
                        })
                        .into_iter()
                        .collect(),
                ),
                "handoff" => Yaml::Mapping(
                    options
                        .agent_queue
                        .status
                        .as_deref()
                        .map(|id| (yaml_key("status"), yaml_key(id)))
                        .into_iter()
                        .collect(),
                ),
                _ => defaults
                    .get(&yaml_key(key))
                    .cloned()
                    .unwrap_or_else(|| Yaml::Sequence(Vec::new())),
            });
            let value = node
                .as_ref()
                .map(|node| render_node(&path, node))
                .transpose()?;
            new = replace_scoped_setting(&path, &new, Some(index), key, value.as_deref())?;
        }
        let updated = parse_settings(root, &path, &new)?;
        let new_options = updated.effective(&updated.boards[index]);
        let (cards, _) = config.read_board(root, &config.boards[index]);
        if cards.iter().any(|card| match group {
            "areas" => card.area.as_ref().is_some_and(|area| {
                options.areas.contains(area) && !new_options.areas.contains(area)
            }),
            "columns" => new_options.validate_status(&card.status).is_err(),
            "priorities" => card.priority.as_ref().is_some_and(|priority| {
                options.validate_priority(priority).is_ok()
                    && new_options.validate_priority(priority).is_err()
            }),
            _ => false,
        }) {
            return Err(WriteError::Refused(
                "existing tasks use settings that would be removed".into(),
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
        Self::apply_board_change(root, expected, change, false, true)
    }

    pub fn edit_board(
        &self,
        root: &Path,
        change: BoardChange<'_>,
        dry_run: bool,
    ) -> Result<(), WriteError> {
        Self::apply_board_change(root, &self.config_version, change, dry_run, false)
    }

    fn apply_board_change(
        root: &Path,
        expected: &str,
        change: BoardChange<'_>,
        dry_run: bool,
        allow_empty: bool,
    ) -> Result<(), WriteError> {
        let root = root
            .canonicalize()
            .map_err(|error| settings_error(root, &error))?;
        let root = root.as_path();
        resolve_board_path(root, "settings", Path::new(".tasklode"))
            .map_err(WriteError::Invalid)?;
        let path = root.join(CONFIG);
        let text = read_settings(&path)?;
        if version(text.as_bytes()) != expected {
            return Err(WriteError::Conflict(path));
        }

        let config = parse_settings(root, &path, &text)?;
        let normalized;
        let mut yaml = read_mapping(&text).map_err(|error| settings_error(&path, &error))?;
        let Some(Yaml::Sequence(boards)) = yaml.get_mut(&yaml_key("boards")) else {
            return Err(WriteError::File("expected a boards list".into()));
        };
        let mut folder = None;
        let mut movement = None;
        let mut deletion = None;
        let mut default = None;
        let mut fields = Vec::new();
        let (index, operation) = match change {
            BoardChange::Add {
                id,
                path: board_path,
            } => {
                available_id(&config, id)?;
                normalized = portable_path(board_path)?;
                let board_path = Path::new(&normalized);
                folder = Some(resolve_new_board_folder(root, id, board_path)?);
                (0, EntryEdit::Append(id, board_path))
            }
            BoardChange::Rename { id, replacement }
            | BoardChange::RenameFolder { id, replacement } => {
                let index = config.board_index(id)?;
                if id == replacement && matches!(change, BoardChange::Rename { .. }) {
                    return Ok(());
                }
                available_id(&config, replacement)?;
                fields.push(("id", replacement));
                if config.default_board.as_deref() == Some(id) {
                    default = Some(replacement);
                }
                if matches!(change, BoardChange::RenameFolder { .. }) {
                    let board = &config.boards[index];
                    if board.path.file_name().and_then(|name| name.to_str()) != Some(id) {
                        return Err(WriteError::Invalid(format!(
                            "board {id} folder must be named {id} to rename it"
                        )));
                    }
                    normalized = portable_path(&board.path.with_file_name(replacement))?;
                    movement = Some(folder_move(root, &config, index, Path::new(&normalized))?);
                    fields.push(("path", normalized.as_str()));
                }
                (index, EntryEdit::Fields)
            }
            BoardChange::SetPath {
                id,
                path: board_path,
            }
            | BoardChange::Move {
                id,
                path: board_path,
            } => {
                let index = config.board_index(id)?;
                normalized = portable_path(board_path)?;
                let board_path = Path::new(&normalized);
                if matches!(change, BoardChange::Move { .. }) {
                    movement = Some(folder_move(root, &config, index, board_path)?);
                } else {
                    folder = Some(resolve_new_board_folder(root, id, board_path)?);
                }
                fields.push(("path", normalized.as_str()));
                (index, EntryEdit::Fields)
            }
            BoardChange::Remove { id } | BoardChange::Delete { id } => {
                let index = config.board_index(id)?;
                if boards.len() == 1
                    && (!allow_empty || matches!(change, BoardChange::Delete { .. }))
                {
                    return Err(WriteError::Refused("cannot remove the last board".into()));
                }
                if matches!(change, BoardChange::Delete { .. }) {
                    deletion = Some(source_folder(root, &config, index)?);
                }
                boards.remove(index);
                if !boards.is_empty() && config.default_board.as_deref() == Some(id) {
                    default = Some(config.boards[usize::from(index == 0)].id.as_str());
                }
                (index, EntryEdit::Remove)
            }
            BoardChange::Default { id } => {
                let index = config.board_index(id)?;
                boards[..=index].rotate_right(1);
                if config.default_board.is_some() {
                    default = Some(id);
                }
                (index, EntryEdit::First)
            }
        };

        if !fields.is_empty() {
            let Yaml::Mapping(board) = &mut boards[index] else {
                return Err(WriteError::File("expected a board mapping".into()));
            };
            for &(key, value) in &fields {
                let field = board
                    .get_mut(&yaml_key(key))
                    .ok_or_else(|| WriteError::File(format!("expected a board {key}")))?;
                *field = yaml_key(value);
            }
        }
        let mut new = edit_entries(&path, &text, index, operation, &fields, boards)?;
        drop(yaml);
        if let Some(default) = default {
            new = replace_setting(&path, &new, "default_board", &quote(default))?;
        }
        parse_settings(root, &path, &new)?;
        if dry_run {
            return Ok(());
        }

        let preference_changes = match change {
            BoardChange::Rename { id, replacement }
            | BoardChange::RenameFolder { id, replacement } => {
                crate::preferences::board_rename_changes(root, id, replacement)?
            }
            _ => Vec::new(),
        };

        if let Some((source, target)) = movement {
            fs::create_dir_all(target.parent().unwrap())
                .map_err(|error| settings_error(&target, &error))?;
            let mut changes = preference_changes;
            changes.push((path, text, new));
            return rename_then_write(&source, &target, || write_changes(&changes));
        }

        if let Some(source) = deletion {
            // Detach the folder first so a config conflict cannot delete a
            // board that is still configured.
            let staging = source.with_file_name(format!(".tasklode-delete-{}", std::process::id()));
            fs::create_dir(&staging).map_err(|error| settings_error(&staging, &error))?;
            let target = staging.join("board");
            if let Err(error) =
                rename_then_write(&source, &target, || write_if_unchanged(&path, &text, &new))
            {
                let _ = fs::remove_dir(&staging);
                return Err(error);
            }
            return fs::remove_dir_all(&staging).map_err(|error| {
                WriteError::File(format!(
                    "board removed from config, but could not fully delete {}: {error}",
                    target.display()
                ))
            });
        }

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
        let mut changes = preference_changes;
        if new != text {
            changes.push((path, text, new));
        }
        write_changes(&changes)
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

enum EntryEdit<'a> {
    Append(&'a str, &'a Path),
    Fields,
    Remove,
    First,
}

fn edit_entries(
    path: &Path,
    text: &str,
    index: usize,
    operation: EntryEdit<'_>,
    fields: &[(&str, &str)],
    boards: &[Yaml<'_>],
) -> Result<String, WriteError> {
    if let EntryEdit::Append(id, folder) = operation {
        return append_board(path, text, id, folder);
    }
    if matches!(operation, EntryEdit::Fields) {
        return edit_mapping_at(path, text, Some(index), |mapping| {
            let mut mapping = mapping.to_owned();
            for &(key, value) in fields {
                mapping = replace_setting(path, &mapping, key, &quote(value))?;
            }
            Ok(mapping)
        });
    }
    let render = || replace_node(path, text, "boards", Yaml::Sequence(boards.to_vec()));
    if boards.is_empty() {
        return render();
    }
    let Some((_, _, entries)) = block_list_entries(text, "boards") else {
        return render();
    };
    if entries.len() != boards.len() + usize::from(matches!(operation, EntryEdit::Remove)) {
        return render();
    }
    let span = entries[index].clone();
    let mut new = text.to_owned();
    match operation {
        EntryEdit::Remove => new.replace_range(span, ""),
        EntryEdit::First if index != 0 => {
            let entry = &text[span.clone()];
            new.replace_range(span, "");
            let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
            new.insert_str(entries[0].start, entry);
            if !entry.ends_with('\n') {
                new.insert_str(entries[0].start + entry.len(), eol);
            }
        }
        EntryEdit::First => {}
        EntryEdit::Append(..) | EntryEdit::Fields => unreachable!(),
    }
    let mut expected = read_mapping(text).map_err(|error| settings_error(path, &error))?;
    *expected.get_mut(&yaml_key("boards")).unwrap() = Yaml::Sequence(boards.to_vec());
    if read_mapping(&new).map_err(|error| settings_error(path, &error))? != expected {
        return Err(WriteError::Refused(
            "board edit would change other settings".into(),
        ));
    }
    Ok(new)
}

pub(crate) fn replace_scoped_setting(
    path: &Path,
    text: &str,
    scope: Option<usize>,
    key: &str,
    value: Option<&str>,
) -> Result<String, WriteError> {
    edit_mapping_at(path, text, scope, |mapping| {
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let edit = value.map_or(Edit::Remove { key }, |value| Edit::Set { key, value });
        edit::apply(mapping, edit, eol).map_err(|error| settings_error(path, &error))
    })
}

fn edit_mapping_at(
    path: &Path,
    text: &str,
    scope: Option<usize>,
    change: impl FnOnce(&str) -> Result<String, WriteError>,
) -> Result<String, WriteError> {
    let Some(index) = scope else {
        return change(text);
    };
    let unsupported = unsupported_board_mapping;
    let Some((indent, _, entries)) = block_list_entries(text, "boards") else {
        return edit_flow_board(path, text, index, change);
    };
    let span = entries.get(index).ok_or_else(unsupported)?.clone();
    let entry = &text[span.clone()];
    let after_dash = &entry[indent + 1..];
    let width = entry.len() - after_dash.trim_start_matches(' ').len();
    let padding = " ".repeat(width);
    let mut lines = entry.split_inclusive('\n');
    let first = lines.next().ok_or_else(unsupported)?;
    let first = first.get(width..).ok_or_else(unsupported)?;
    if first.starts_with('{') {
        return edit_flow_board(path, text, index, change);
    }
    if first.trim().is_empty() || first.starts_with(['&', '*', '!']) {
        return Err(unsupported());
    }
    let mut mapping = first.to_owned();
    for line in lines {
        mapping.push_str(line.strip_prefix(&padding).unwrap_or(line));
    }
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    if !mapping.ends_with('\n') {
        mapping.push_str(eol);
    }
    let mut edited = change(&mapping)?;
    if !entry.ends_with('\n') && edited.ends_with(eol) {
        edited.truncate(edited.len() - eol.len());
    }
    let mut lines = edited.split_inclusive('\n');
    let first = lines.next().ok_or_else(unsupported)?;
    let mut replacement = format!("{}{first}", &entry[..width]);
    for line in lines {
        if !line.trim_matches(['\r', '\n']).is_empty() {
            replacement.push_str(&padding);
        }
        replacement.push_str(line);
    }
    replace_board_mapping(path, text, index, span, &mapping, &edited, &replacement)
}

fn unsupported_board_mapping() -> WriteError {
    WriteError::Refused(
        "write board overrides using a block or single-line flow mapping in config.yml".into(),
    )
}

fn edit_flow_board(
    path: &Path,
    text: &str,
    index: usize,
    change: impl FnOnce(&str) -> Result<String, WriteError>,
) -> Result<String, WriteError> {
    let unsupported = unsupported_board_mapping;
    let docs = MarkedYaml::load_from_str(text).map_err(|error| settings_error(path, &error))?;
    let entry = docs
        .first()
        .and_then(|doc| doc.get("boards"))
        .and_then(|boards| boards.data.as_vec())
        .and_then(|boards| boards.get(index))
        .ok_or_else(unsupported)?;
    let offset = |index| {
        text.char_indices()
            .nth(index)
            .map_or(text.len(), |(offset, _)| offset)
    };
    let start = offset(entry.span.start.index());
    let end = offset(entry.span.end.index()) + 1;
    let body = text
        .get(start..end)
        .and_then(|entry| entry.strip_prefix('{'))
        .and_then(|entry| entry.strip_suffix('}'))
        .ok_or_else(unsupported)?;
    // shortcut: preserve single-line flow mappings; use block mappings for multiline edits.
    if body.contains(['\n', '\r']) {
        return Err(unsupported());
    }
    let prefix = &body[..body.len() - body.trim_start().len()];
    let fields = body.trim();
    let suffix = &body[body.trim_end().len()..];
    let (fields, trailing_comma) = fields
        .strip_suffix(',')
        .map_or((fields, ""), |fields| (fields, ","));
    let keys = entry.data.as_mapping().ok_or_else(unsupported)?;
    let starts: Vec<_> = keys
        .keys()
        .map(|key| offset(key.span.start.index()))
        .collect();
    let field_start = start + 1 + prefix.len();
    let mut separators = vec![field_start];
    for pair in starts.windows(2) {
        let comma = text
            .get(pair[0]..pair[1])
            .and_then(|part| part.rfind(','))
            .ok_or_else(unsupported)?;
        separators.push(pair[0] + comma + 1);
    }
    separators.push(field_start + fields.len() + 1);
    let pairs: Vec<_> = separators
        .windows(2)
        .map(|pair| text.get(pair[0]..pair[1] - 1).ok_or_else(unsupported))
        .collect::<Result<_, _>>()?;
    let mapping: String = pairs
        .iter()
        .map(|pair| format!("{}\n", pair.trim()))
        .collect();
    let edited = change(&mapping)?;
    let old = read_mapping(&mapping).map_err(|error| settings_error(path, &error))?;
    let wanted = read_mapping(&edited).map_err(|error| settings_error(path, &error))?;
    let mut replacement = Vec::new();
    for (key, value) in &wanted {
        if let Some(position) = old.keys().position(|existing| existing == key) {
            let pair = pairs[position];
            if old.get(key) == Some(value) {
                replacement.push(pair.to_owned());
            } else {
                let leading = &pair[..pair.len() - pair.trim_start().len()];
                let trailing = &pair[pair.trim_end().len()..];
                replacement.push(format!(
                    "{leading}{}: {}{trailing}",
                    flow_value(path, key)?,
                    flow_value(path, value)?
                ));
            }
        } else {
            replacement.push(format!(
                " {}: {}",
                flow_value(path, key)?,
                flow_value(path, value)?
            ));
        }
    }
    let replacement = format!(
        "{{{prefix}{}{trailing_comma}{suffix}}}",
        replacement.join(",")
    );
    replace_board_mapping(
        path,
        text,
        index,
        start..end,
        &mapping,
        &edited,
        &replacement,
    )
}

fn flow_value(path: &Path, node: &Yaml) -> Result<String, WriteError> {
    if let Some(seq) = node.as_vec() {
        let entries = seq
            .iter()
            .map(|node| flow_value(path, node))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(format!("[{}]", entries.join(", ")))
    } else if let Some(map) = node.as_mapping() {
        let entries = map
            .iter()
            .map(|(key, value)| {
                Ok(format!(
                    "{}: {}",
                    flow_value(path, key)?,
                    flow_value(path, value)?
                ))
            })
            .collect::<Result<Vec<_>, WriteError>>()?;
        Ok(format!("{{{}}}", entries.join(", ")))
    } else if let Some(value) = node.as_str() {
        Ok(quote(value))
    } else {
        render_node(path, node)
    }
}

fn replace_board_mapping(
    path: &Path,
    text: &str,
    index: usize,
    span: std::ops::Range<usize>,
    mapping: &str,
    edited: &str,
    replacement: &str,
) -> Result<String, WriteError> {
    let mut expected = read_mapping(text).map_err(|error| settings_error(path, &error))?;
    let Some(Yaml::Sequence(boards)) = expected.get_mut(&yaml_key("boards")) else {
        return Err(unsupported_board_mapping());
    };
    if boards.get(index)
        != Some(&Yaml::Mapping(
            read_mapping(mapping).map_err(|error| settings_error(path, &error))?,
        ))
    {
        return Err(unsupported_board_mapping());
    }
    boards[index] =
        Yaml::Mapping(read_mapping(edited).map_err(|error| settings_error(path, &error))?);
    let mut new = text.to_owned();
    new.replace_range(span, replacement);
    if read_mapping(&new).map_err(|error| settings_error(path, &error))? != expected {
        return Err(WriteError::Refused(
            "board edit would change other settings".into(),
        ));
    }
    Ok(new)
}

/// Normalize a repository-relative board folder independently of the host OS.
pub fn portable_path(path: &Path) -> Result<String, WriteError> {
    let path = path
        .to_str()
        .ok_or_else(|| WriteError::Invalid("board folder must be UTF-8".into()))?;
    let path = path.replace('\\', "/");
    let parts = path.split('/');
    if path.is_empty()
        || path.starts_with('/')
        || parts.clone().any(|part| {
            part == ".."
                || (part.as_bytes().get(1) == Some(&b':')
                    && part.as_bytes()[0].is_ascii_alphabetic())
        })
    {
        return Err(WriteError::Invalid(
            "use a repository-relative board folder without `..`".into(),
        ));
    }
    let path = parts
        .filter(|part| !part.is_empty() && *part != ".")
        .collect::<Vec<_>>()
        .join("/");
    Ok(if path.is_empty() { ".".into() } else { path })
}

fn overlaps(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        let prefix = |a: &Path, b: &Path| {
            let mut a = a.components();
            b.components().all(|part| {
                a.next().is_some_and(|component| {
                    component.as_os_str().eq_ignore_ascii_case(part.as_os_str())
                })
            })
        };
        prefix(a, b) || prefix(b, a)
    } else {
        a.starts_with(b) || b.starts_with(a)
    }
}

fn source_folder(root: &Path, config: &Config, index: usize) -> Result<PathBuf, WriteError> {
    let BoardDef {
        path,
        resolved_path,
        ..
    } = &config.boards[index];
    let folder = root.join(path.components().collect::<PathBuf>());
    let metadata = resolve_board_path(root, "settings", Path::new(".tasklode"))
        .map_err(WriteError::Invalid)?;
    if folder != *resolved_path
        || !folder.is_dir()
        || metadata.starts_with(&folder)
        || overlaps(&folder, &metadata.join("preferences"))
        || overlaps(&folder, &root.join(".git"))
        || config
            .boards
            .iter()
            .enumerate()
            .any(|(i, other)| i != index && overlaps(&folder, &other.resolved_path))
    {
        return Err(WriteError::Refused(format!(
            "cannot move or delete board folder {}",
            folder.display()
        )));
    }
    Ok(folder)
}

fn require_missing(path: &Path) -> Result<(), WriteError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(WriteError::Refused(format!(
            "target already exists: {}",
            path.display()
        ))),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(settings_error(path, &error)),
    }
}

fn rename_then_write(
    source: &Path,
    target: &Path,
    write: impl FnOnce() -> Result<(), WriteError>,
) -> Result<(), WriteError> {
    // shortcut: recheck the target before rename, use platform no-replace
    // calls if concurrent external folder creation must be supported.
    require_missing(target)?;
    fs::rename(source, target).map_err(|error| settings_error(target, &error))?;
    // shortcut: roll back write errors, add a journal for process interruption.
    write().or_else(|error| {
        require_missing(source)
            .and_then(|()| fs::rename(target, source).map_err(|e| settings_error(source, &e)))
            .map_err(|rollback| {
                WriteError::File(format!(
                    "{error}; could not restore {} from {}: {rollback}",
                    source.display(),
                    target.display()
                ))
            })?;
        Err(error)
    })
}

fn folder_move(
    root: &Path,
    config: &Config,
    index: usize,
    path: &Path,
) -> Result<(PathBuf, PathBuf), WriteError> {
    let source = source_folder(root, config, index)?;
    let target = resolve_new_board_folder(root, &config.boards[index].id, path)?;
    require_missing(&root.join(path))?;
    if overlaps(&source, &target)
        || overlaps(&target, &root.join(".git"))
        || config
            .boards
            .iter()
            .enumerate()
            .any(|(i, other)| i != index && overlaps(&target, &other.resolved_path))
    {
        return Err(WriteError::Refused(format!(
            "target overlaps another folder: {}",
            target.display()
        )));
    }
    Ok((source, target))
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
    let value = render_node(path, &node)?;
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

fn render_node(path: &Path, node: &Yaml) -> Result<String, WriteError> {
    let mut rendered = String::new();
    YamlEmitter::new(&mut rendered)
        .dump(node)
        .map_err(|error| settings_error(path, &error))?;
    let body = rendered.strip_prefix("---\n").unwrap_or(&rendered);
    Ok(
        if !node.is_sequence() && !node.is_mapping() || matches!(body, "[]" | "{}") {
            body.to_owned()
        } else {
            body.split('\n').map(|line| format!("\n  {line}")).collect()
        },
    )
}

pub(crate) fn append_board(
    path: &Path,
    text: &str,
    id: &str,
    folder: &Path,
) -> Result<String, WriteError> {
    // Config is shared across systems, so always store `/` separators.
    let normalized = portable_path(folder)?;
    let folder = Path::new(&normalized);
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

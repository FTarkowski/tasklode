//! Changing board settings in `.tasklode/config.yml`.

use std::collections::HashSet;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

use crate::TaskFile;
use crate::board::{BoardOptions, Config, Status, valid_color};
use crate::board_settings::replace_scoped_setting;
use crate::edit::{self, Edit};

/// Fields to change on one status. Absent fields stay as they are; for
/// `color` and `description`, `null` removes the value.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusPatch {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub color: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub description: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub limit: Option<Option<u32>>,
    #[serde(default, deserialize_with = "present")]
    pub auto_archive_days: Option<Option<u32>>,
}

/// A column to add at the end of the board.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewStatus {
    pub id: String,
    #[serde(flatten)]
    pub settings: StatusPatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Left,
    Right,
}

// Tells a field sent as `null` (Some(None)) apart from a missing field (None).
pub(crate) fn present<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(d).map(Some)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteError {
    /// The requested task or board does not exist.
    NotFound(String),
    /// The request is not valid (unknown status, bad color, empty name, ...).
    Invalid(String),
    /// The board's content does not allow it (e.g. a column still in use).
    Refused(String),
    /// The file changed on disk while it was being updated; try again.
    Conflict(std::path::PathBuf),
    /// Another write holds the lock or temporary file.
    Busy(std::path::PathBuf),
    /// The task cannot be claimed from this snapshot.
    ClaimConflict(String),
    /// The file cannot be read, parsed, edited safely or written.
    File(String),
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(m)
            | Self::Invalid(m)
            | Self::Refused(m)
            | Self::File(m)
            | Self::ClaimConflict(m) => f.write_str(m),
            Self::Busy(path) if path.ends_with(crate::tasks::ID_LOCK) => write!(
                f,
                "{}: task ID allocation is busy; try again",
                path.display()
            ),
            Self::Busy(path)
                if path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        name.starts_with("setup-manifest") && name.ends_with(".json")
                    }) =>
            {
                write!(f, "{}: setup manifest is busy; try again", path.display())
            }
            Self::Busy(path) => write!(
                f,
                "{}: a write is already in progress or left a temporary file",
                path.display()
            ),
            Self::Conflict(path) => {
                write!(
                    f,
                    "{}: the file changed on disk; reload and try again",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for WriteError {}

pub(crate) const CONFIG: &str = ".tasklode/config.yml";
pub(crate) const USERS: &str = ".tasklode/users.yml";

const NAME_MAX: usize = 60;
const DESCRIPTION_MAX: usize = 500;

impl Config {
    pub fn set_project_name(root: &Path, name: &str) -> Result<(), WriteError> {
        let trimmed = name.trim();
        if trimmed.chars().count() > NAME_MAX
            || name
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        {
            return Err(WriteError::Invalid(
                "project name must be one line of up to 60 characters without control characters"
                    .into(),
            ));
        }
        let (path, text) = read_config(root)?;
        let value = (!trimmed.is_empty()).then(|| quote(trimmed));
        let new = replace_scoped_setting(&path, &text, None, "name", value.as_deref())?;
        parse_settings(root, &path, &new)?;
        write_if_unchanged(&path, &text, &new)
    }

    pub fn set_id_prefix(root: &Path, prefix: &str) -> Result<(), WriteError> {
        if !valid_id_prefix(prefix) {
            return Err(WriteError::Invalid(
                "ID prefix must start with A-Z and contain up to 10 uppercase letters or digits"
                    .into(),
            ));
        }
        edit_config(root, "id_prefix", |_| Ok((quote(prefix), ())))
    }

    pub fn set_done_statuses(
        root: &Path,
        board: Option<&str>,
        statuses: &[String],
    ) -> Result<(), WriteError> {
        edit_board_option(root, board, "done_statuses", |config, scope| {
            let options = config.options_for_scope(scope);
            for (index, id) in statuses.iter().enumerate() {
                options.validate_status(id)?;
                if statuses[..index].contains(id) {
                    return Err(WriteError::Invalid(format!(
                        "status `{id}` is listed twice"
                    )));
                }
            }
            Ok((render_string_list(statuses), ()))
        })
    }

    pub fn add_area(
        root: &Path,
        board: Option<&str>,
        name: &str,
    ) -> Result<Vec<String>, WriteError> {
        let name = valid_area_name(name)?;
        edit_board_option(root, board, "areas", |config, scope| {
            let mut areas = config.options_for_scope(scope).areas.clone();
            if areas.iter().any(|area| area == name) {
                return Err(WriteError::Invalid(format!("area `{name}` already exists")));
            }
            areas.push(name.to_owned());
            Ok((render_string_list(&areas), areas))
        })
    }

    /// Rename an area or clear its assignments on the boards sharing its list.
    pub fn change_area(
        root: &Path,
        board: Option<&str>,
        name: &str,
        replacement: Option<&str>,
    ) -> Result<Vec<String>, WriteError> {
        let replacement = replacement.map(valid_area_name).transpose()?;
        let (path, text) = read_config(root)?;
        let config = parse_settings(root, &path, &text)?;
        let scope = config.setting_scope(board, "areas")?;
        let mut areas = config.options_for_scope(scope).areas.clone();
        let index = areas
            .iter()
            .position(|area| area == name)
            .ok_or_else(|| WriteError::NotFound(format!("no area `{name}`")))?;

        match replacement {
            Some(next) if next == name => return Ok(areas),
            Some(next) => {
                if areas.iter().any(|area| area == next) {
                    return Err(WriteError::Invalid(format!("area `{next}` already exists")));
                }
                areas[index] = next.into();
            }
            None => {
                areas.remove(index);
            }
        }
        let updated_config = replace_scoped_setting(
            &path,
            &text,
            scope,
            "areas",
            Some(&render_string_list(&areas)),
        )?;
        let replacement = replacement.map(quote);
        let mut seen = HashSet::new();
        let mut changes = Vec::new();
        for board in config.boards_using(scope, "areas") {
            let (cards, _) = config.read_board(root, board);
            for card in cards
                .into_iter()
                .filter(|card| card.area.as_deref() == Some(name))
            {
                let task_path = crate::tasks::task_target(root, &root.join(&card.path))?;
                if !seen.insert(task_path.clone()) {
                    continue;
                }
                let task_text = read_settings(&task_path)?;
                let current = config
                    .card(card.path, &task_text)
                    .map_err(|_| WriteError::Conflict(task_path.clone()))?;
                if current.version != card.version {
                    return Err(WriteError::Conflict(task_path));
                }
                let mut file = TaskFile::parse(&task_text)
                    .map_err(|error| settings_error(&task_path, &error))?;
                let edit = match &replacement {
                    Some(value) => Edit::Set {
                        key: &config.fields.area,
                        value,
                    },
                    None => Edit::Remove {
                        key: &config.fields.area,
                    },
                };
                file.apply(edit)
                    .map_err(|error| settings_error(&task_path, &error))?;
                changes.push((task_path, task_text, file.to_text()));
            }
        }
        config.check_setting_task_scope(root, scope, "areas", &changes)?;
        changes.push((path, text, updated_config));
        write_changes(&changes)?;
        Ok(areas)
    }

    /// Apply `patch` to status `id`.
    pub fn update_status(
        root: &Path,
        board: Option<&str>,
        id: &str,
        patch: &StatusPatch,
    ) -> Result<(), WriteError> {
        edit_statuses(root, board, |_, _, options| {
            apply_patch(find(&mut options.statuses, id)?, patch)
        })
    }

    /// Add a column at the end.
    pub fn add_status(root: &Path, board: Option<&str>, new: &NewStatus) -> Result<(), WriteError> {
        let id = &new.id;
        let valid_id = id.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && id.len() <= NAME_MAX;
        if !valid_id {
            return Err(WriteError::Invalid("id must use a-z, 0-9 and -".into()));
        }
        edit_statuses(root, board, |_, _, options| {
            if options.statuses.iter().any(|s| s.id == *id) {
                return Err(WriteError::Invalid(format!("status `{id}` already exists")));
            }
            let mut status = Status {
                id: id.clone(),
                name: id.clone(),
                color: None,
                description: None,
                limit: None,
                in_progress: false,
                review: false,
                auto_archive_days: None,
                unsupported: Vec::new(),
            };
            apply_patch(&mut status, &new.settings)?;
            options.statuses.push(status);
            Ok(())
        })
    }

    /// Remove a column that no task file uses, on any board.
    pub fn delete_status(root: &Path, board: Option<&str>, id: &str) -> Result<(), WriteError> {
        edit_statuses(root, board, |config, scope, options| {
            find(&mut options.statuses, id)?;
            let uses_queue = |options: &BoardOptions| {
                options.agent_queue.status.as_deref() == Some(id)
                    || options
                        .agent_queue
                        .columns
                        .as_ref()
                        .is_some_and(|columns| columns.iter().any(|column| column == id))
            };
            if uses_queue(options)
                || config
                    .boards_using(scope, "statuses")
                    .any(|board| uses_queue(config.effective(board)))
            {
                return Err(WriteError::Refused(format!(
                    "agent queue settings still use `{id}`; update them first"
                )));
            }
            if scope.is_none() && options.statuses.len() == 1 {
                return Err(WriteError::Invalid(
                    "repository defaults need at least one column".into(),
                ));
            }
            let used = config
                .boards_using(scope, "statuses")
                .flat_map(|board| config.read_board(root, board).0)
                .filter(|card| card.status == id)
                .count();
            if used > 0 {
                return Err(WriteError::Refused(format!(
                    "{used} task(s) still use `{id}` (archived ones included); move them first"
                )));
            }
            options.statuses.retain(|status| status.id != id);
            Ok(())
        })
    }

    /// Swap a column with its neighbour.
    pub fn move_status(
        root: &Path,
        board: Option<&str>,
        id: &str,
        direction: Direction,
    ) -> Result<(), WriteError> {
        edit_statuses(root, board, |_, _, options| {
            let i = options.statuses.iter().position(|s| s.id == id);
            let i = i.ok_or_else(|| WriteError::Invalid(format!("no status `{id}`")))?;
            let j = match direction {
                Direction::Left => i.checked_sub(1),
                Direction::Right => Some(i + 1).filter(|&j| j < options.statuses.len()),
            };
            let j =
                j.ok_or_else(|| WriteError::Invalid("the column is already at the edge".into()))?;
            options.statuses.swap(i, j);
            Ok(())
        })
    }
}

pub(crate) fn valid_id_prefix(prefix: &str) -> bool {
    prefix.starts_with(|c: char| c.is_ascii_uppercase())
        && prefix.len() <= 10
        && prefix
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
}

fn find<'a>(statuses: &'a mut [Status], id: &str) -> Result<&'a mut Status, WriteError> {
    statuses
        .iter_mut()
        .find(|s| s.id == id)
        .ok_or_else(|| WriteError::Invalid(format!("no status `{id}`")))
}

/// Change the parsed config with `change`, then rewrite only the `statuses` key.
fn edit_statuses(
    root: &Path,
    board: Option<&str>,
    change: impl FnOnce(&Config, Option<usize>, &mut BoardOptions) -> Result<(), WriteError>,
) -> Result<(), WriteError> {
    edit_board_option(root, board, "statuses", |config, scope| {
        let mut options = config.options_for_scope(scope).clone();
        // The list is rewritten from known fields, so refuse rather than drop someone's keys.
        if let Some(status) = options.statuses.iter().find(|s| !s.unsupported.is_empty()) {
            return Err(WriteError::Refused(format!(
                "status `{}` in config.yml has {}, which Tasklode cannot keep when it rewrites the columns; edit config.yml by hand",
                status.id,
                status
                    .unsupported
                    .iter()
                    .map(|key| format!("`{key}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        change(config, scope, &mut options)?;
        let value = if options.statuses.is_empty() {
            "[]".into()
        } else {
            render_statuses(&options.statuses)
        };
        Ok((value, ()))
    })
}

pub(crate) fn edit_board_option<T>(
    root: &Path,
    board: Option<&str>,
    key: &str,
    change: impl FnOnce(&Config, Option<usize>) -> Result<(String, T), WriteError>,
) -> Result<T, WriteError> {
    let (path, text) = read_config(root)?;
    let config = parse_settings(root, &path, &text)?;
    let scope = config.setting_scope(board, key)?;
    let (value, result) = change(&config, scope)?;
    let new = replace_scoped_setting(&path, &text, scope, key, Some(&value))?;
    parse_settings(root, &path, &new)?;
    write_if_unchanged(&path, &text, &new)?;
    Ok(result)
}

pub(crate) fn edit_config<T>(
    root: &Path,
    key: &str,
    change: impl FnOnce(Config) -> Result<(String, T), WriteError>,
) -> Result<T, WriteError> {
    let (path, text) = read_config(root)?;
    let (value, result) = change(parse_settings(root, &path, &text)?)?;
    let new = replace_setting(&path, &text, key, &value)?;
    write_if_unchanged(&path, &text, &new)?;
    Ok(result)
}

pub(crate) fn settings_error(path: &Path, error: &dyn std::fmt::Display) -> WriteError {
    WriteError::File(format!("{}: {error}", path.display()))
}

pub(crate) fn safe_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

/// Check every component before accessing metadata or setup files, including new files.
pub(crate) fn checked_path(root: &Path, relative: &Path) -> Result<PathBuf, WriteError> {
    if !safe_relative(relative) {
        return Err(WriteError::Invalid(format!(
            "invalid repository path: {}",
            relative.display()
        )));
    }
    let mut path = root.to_path_buf();
    for part in relative.components() {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_symlink() => {
                return Err(WriteError::Refused(format!(
                    "symbolic link at {} is not allowed",
                    path.display()
                )));
            }
            Ok(meta) if !(meta.is_dir() || meta.is_file()) => {
                return Err(WriteError::Conflict(path));
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(settings_error(&path, &error)),
        }
    }
    Ok(path)
}

pub(crate) fn read_config(root: &Path) -> Result<(PathBuf, String), WriteError> {
    let path = checked_path(root, Path::new(CONFIG))?;
    let text = read_settings(&path)?;
    Ok((path, text))
}

pub(crate) fn read_settings(path: &Path) -> Result<String, WriteError> {
    fs::read_to_string(path).map_err(|error| settings_error(path, &error))
}

pub(crate) fn parse_settings(root: &Path, path: &Path, text: &str) -> Result<Config, WriteError> {
    Config::parse(root, text).map_err(|error| settings_error(path, &error))
}

pub(crate) fn replace_setting(
    path: &Path,
    text: &str,
    key: &str,
    value: &str,
) -> Result<String, WriteError> {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    edit::apply(text, Edit::Set { key, value }, eol).map_err(|error| settings_error(path, &error))
}

pub(crate) fn valid_area_name(name: &str) -> Result<&str, WriteError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > NAME_MAX || name.chars().any(char::is_control) {
        return Err(WriteError::Invalid(
            "area name must be one line of 1 to 60 characters".into(),
        ));
    }
    Ok(name)
}

pub(crate) fn render_string_list(values: &[String]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|value| quote(value))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

pub(crate) fn write_changes(changes: &[(PathBuf, String, String)]) -> Result<(), WriteError> {
    write_changes_then(changes, || Ok(()))
}

// shortcut: rollback handles write errors, add a journal if recovery after process
// termination between file writes is needed.
pub(crate) fn write_changes_then(
    changes: &[(PathBuf, String, String)],
    finish: impl FnOnce() -> Result<(), WriteError>,
) -> Result<(), WriteError> {
    let failure = changes
        .iter()
        .enumerate()
        .find_map(|(index, (path, old, new))| {
            write_if_unchanged(path, old, new)
                .err()
                .map(|error| (index, error))
        })
        .or_else(|| finish().err().map(|error| (changes.len(), error)));
    let Some((index, error)) = failure else {
        return Ok(());
    };
    let failures: Vec<_> = changes[..index]
        .iter()
        .rev()
        .filter_map(|(path, old, new)| write_if_unchanged(path, new, old).err())
        .map(|error| error.to_string())
        .collect();
    if failures.is_empty() {
        return Err(error);
    }
    Err(WriteError::File(format!(
        "{error}; could not roll back: {}",
        failures.join(", ")
    )))
}

fn apply_patch(status: &mut Status, patch: &StatusPatch) -> Result<(), WriteError> {
    let invalid = |m: &str| Err(WriteError::Invalid(m.into()));
    if let Some(name) = &patch.name {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > NAME_MAX || name.contains(['\n', '\r']) {
            return invalid("name must be one line of 1 to 60 characters");
        }
        status.name = name.to_owned();
    }
    if let Some(color) = &patch.color {
        if color.as_deref().is_some_and(|c| !valid_color(c)) {
            return invalid("color must be a palette name or #rrggbb");
        }
        status.color = color.clone();
    }
    if let Some(description) = &patch.description {
        let d = description
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty());
        if d.is_some_and(|d| d.chars().count() > DESCRIPTION_MAX) {
            return invalid("description must be at most 500 characters");
        }
        status.description = d.map(str::to_owned);
    }
    if let Some(limit) = patch.limit {
        if limit == Some(0) {
            return invalid("limit must be a positive number");
        }
        status.limit = limit;
    }
    if let Some(days) = patch.auto_archive_days {
        if days == Some(0) {
            return invalid("auto-archive days must be a positive number");
        }
        status.auto_archive_days = days;
    }
    Ok(())
}

/// Block list; plain ids for statuses without settings, mappings otherwise.
fn render_statuses(statuses: &[Status]) -> String {
    let mut out = String::new();
    for s in statuses {
        if s.name == s.id
            && s.color.is_none()
            && s.description.is_none()
            && s.limit.is_none()
            && s.auto_archive_days.is_none()
            && !s.in_progress
            && !s.review
        {
            out += &format!("\n  - {}", quote(&s.id));
            continue;
        }
        out += &format!("\n  - id: {}", quote(&s.id));
        if s.name != s.id {
            out += &format!("\n    name: {}", quote(&s.name));
        }
        for (key, value) in [("color", &s.color), ("description", &s.description)] {
            if let Some(v) = value {
                out += &format!("\n    {key}: {}", quote(v));
            }
        }
        if s.in_progress {
            out += "\n    in_progress: true";
        }
        if s.review {
            out += "\n    review: true";
        }
        if let Some(limit) = s.limit {
            out += &format!("\n    limit: {limit}");
        }
        if let Some(days) = s.auto_archive_days {
            out += &format!("\n    auto_archive_days: {days}");
        }
    }
    out
}

/// Plain scalar when it is unambiguous, otherwise a double-quoted YAML string.
pub(crate) fn quote(s: &str) -> String {
    // Letters, digits, spaces and `-_.` need no quotes, unless the text starts
    // with `-`, ends with a space or reads as a bool, null or number.
    let plain = s.starts_with(|c: char| c.is_alphanumeric())
        && !s.starts_with("0x")
        && !s.starts_with("0o")
        && !s.ends_with(' ')
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
        && !matches!(
            s.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "~"
        )
        && s.parse::<f64>().is_err();
    if plain {
        return s.to_owned();
    }
    let mut q = String::from('"');
    for c in s.chars() {
        match c {
            '"' => q += "\\\"",
            '\\' => q += "\\\\",
            '\n' => q += "\\n",
            '\t' => q += "\\t",
            c if c.is_control() => q += &format!("\\u{:04x}", c as u32),
            c => q.push(c),
        }
    }
    q.push('"');
    q
}

/// Atomic replace (temporary file + rename), refused if the file no longer
/// holds `expected`.
// shortcut: external editors can write between the final check and rename, use
// a shared locking protocol if other writers need to coordinate with Tasklode.
pub(crate) fn write_if_unchanged(path: &Path, expected: &str, new: &str) -> Result<(), WriteError> {
    write_settings_file(path, Some(expected), new)
}

pub(crate) fn write_settings_file(
    path: &Path,
    expected: Option<&str>,
    new: &str,
) -> Result<(), WriteError> {
    write_settings_bytes(path, expected.map(str::as_bytes), new.as_bytes())
}

pub(crate) fn write_settings_bytes(
    path: &Path,
    expected: Option<&[u8]>,
    new: &[u8],
) -> Result<(), WriteError> {
    write_file(path, path, expected, new)
}

pub(crate) fn rename_if_unchanged(
    path: &Path,
    destination: &Path,
    expected: &str,
    new: &str,
) -> Result<(), WriteError> {
    write_file(path, destination, Some(expected.as_bytes()), new.as_bytes())
}

// shortcut: age cannot prove a writer has exited, use OS locks if writes can
// stay in flight for ten minutes.
fn stale_task_temp(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.is_file()
            && metadata
                .modified()
                .ok()
                .and_then(|modified| modified.elapsed().ok())
                .is_some_and(|age| age >= std::time::Duration::from_secs(10 * 60))
    })
}

fn write_file(
    path: &Path,
    destination: &Path,
    expected: Option<&[u8]>,
    new: &[u8],
) -> Result<(), WriteError> {
    let file_err = |e: std::io::Error| settings_error(path, &e);
    let mut tmp = path.with_extension("tasklode-tmp");
    let mut recovery = 0;
    let mut f = loop {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(file) => break file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if path.extension().is_some_and(|ext| ext == "md") && stale_task_temp(&tmp) {
                    // Keep the old entry intact. All recovering writers contend
                    // for the same next name with create_new.
                    recovery += 1;
                    tmp = path.with_extension(format!("tasklode-recovery-{recovery}.tasklode-tmp"));
                    continue;
                }
                return Err(if expected.is_some() {
                    WriteError::Busy(path.into())
                } else {
                    file_err(error)
                });
            }
            Err(error) => return Err(file_err(error)),
        }
    };
    let write = f.write_all(new).and_then(|_| f.sync_all());
    drop(f);
    let result = write.map_err(file_err).and_then(|()| {
        let Some(expected) = expected else {
            return fs::hard_link(&tmp, path).map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    WriteError::Conflict(path.into())
                } else {
                    file_err(e)
                }
            });
        };
        let check_source = || {
            if path != destination
                && !fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
            {
                return Err(WriteError::Conflict(path.into()));
            }
            check_contents(path, expected)
        };
        check_source()?;
        if path == destination {
            return fs::rename(&tmp, path).map_err(file_err);
        }
        // Publish complete content without replacing a possibly concurrent destination.
        fs::hard_link(&tmp, destination).map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                WriteError::Conflict(destination.into())
            } else {
                settings_error(destination, &error)
            }
        })?;
        // shortcut: the two names can coexist after a crash, journal if recovery
        // across an interrupted multi-file operation is needed.
        let remove_source = check_source().and_then(|()| fs::remove_file(path).map_err(file_err));
        if let Err(error) = remove_source {
            let cleanup = check_contents(destination, new).and_then(|()| {
                fs::remove_file(destination).map_err(|e| settings_error(destination, &e))
            });
            if let Err(cleanup) = cleanup {
                return Err(WriteError::File(format!(
                    "{error}; could not roll back: {cleanup}"
                )));
            }
            return Err(error);
        }
        Ok(())
    });
    if result.is_err() || expected.is_none() || path != destination {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn check_contents(path: &Path, expected: &[u8]) -> Result<(), WriteError> {
    match fs::read(path) {
        Ok(current) if current == expected => Ok(()),
        Ok(_) => Err(WriteError::Conflict(path.into())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err(WriteError::Conflict(path.into()))
        }
        Err(error) => Err(settings_error(path, &error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempdir;

    fn repo(config: &str) -> tempdir::Dir {
        let dir = tempdir::Dir::new();
        fs::create_dir_all(dir.0.join(".tasklode")).unwrap();
        fs::write(dir.0.join(".tasklode/config.yml"), config).unwrap();
        dir
    }

    fn read(dir: &tempdir::Dir) -> String {
        fs::read_to_string(dir.0.join(".tasklode/config.yml")).unwrap()
    }

    fn patch(json: &str) -> StatusPatch {
        serde_json::from_str(json).unwrap()
    }

    const CONFIG: &str = "# board settings\nstatuses: [todo, doing, done]  # columns\n\nboards:\n  - id: main\n    path: b\n";

    #[test]
    fn adds_areas_without_rewriting_other_settings() {
        let config = format!("{CONFIG}\nareas: [Platform] # keep this comment\ncustom: true\n")
            .replace('\n', "\r\n");
        let dir = repo(&config);
        assert_eq!(
            Config::add_area(&dir.0, None, " Public: site ").unwrap(),
            ["Platform", "Public: site"]
        );
        let expected = config.replace("[Platform]", "[Platform, \"Public: site\"]");
        assert_eq!(read(&dir), expected);
        for invalid in ["Platform", " ", "First\nSecond"] {
            assert!(matches!(
                Config::add_area(&dir.0, None, invalid),
                Err(WriteError::Invalid(_))
            ));
            assert_eq!(read(&dir), expected);
        }

        let dir = repo(CONFIG);
        assert_eq!(
            Config::add_area(&dir.0, None, "Platform").unwrap(),
            ["Platform"]
        );
        assert_eq!(read(&dir), format!("{CONFIG}areas: [Platform]\n"));
    }

    #[test]
    fn changes_area_assignments_across_boards_and_rolls_back_on_failure() {
        let config = "# keep config\nstatuses: [todo]\nareas: [Platform, Other]\nboards:\n  - id: main\n    path: b\n  - id: second\n    path: c\n";
        let dir = repo(config);
        let fixture = |id: &str, archive: &str, area: &str| {
            format!(
                "---\r\ntype: task\r\nid: {id}\r\ntitle: Sample\r\ntask_area: {area}\r\ncustom: [one, two] # keep\r\ntask_status: todo\r\ncreated: 2026-01-01\r\n{archive}---\r\n\r\nText with trailing spaces  "
            )
        };
        let cases = [
            ("b/TL-1.md", fixture("TL-1", "", "Platform")),
            (
                "c/TL-2.md",
                fixture("TL-2", "archived: true\r\n", "Platform"),
            ),
            ("c/TL-3.md", fixture("TL-3", "", "Other")),
        ];
        for (path, text) in &cases {
            let path = dir.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let assert_files = |replacement: &str| {
            for (path, text) in &cases {
                assert_eq!(
                    fs::read_to_string(dir.0.join(path)).unwrap(),
                    text.replace("task_area: Platform\r\n", replacement)
                );
            }
        };
        let blocked = dir.0.join(".tasklode/config.tasklode-tmp");
        fs::write(&blocked, "simulated failed commit").unwrap();
        assert!(Config::change_area(&dir.0, None, "Platform", Some("Website")).is_err());
        assert_eq!(read(&dir), config);
        assert_files("task_area: Platform\r\n");
        fs::remove_file(blocked).unwrap();

        assert!(Config::change_area(&dir.0, None, "Platform", Some("Other")).is_err());
        assert_eq!(
            Config::change_area(&dir.0, None, "Platform", Some("Website")).unwrap(),
            ["Website", "Other"]
        );
        assert_eq!(
            read(&dir),
            config.replace("[Platform, Other]", "[Website, Other]")
        );
        assert_files("task_area: Website\r\n");

        assert_eq!(
            Config::change_area(&dir.0, None, "Website", None).unwrap(),
            ["Other"]
        );
        assert_eq!(read(&dir), config.replace("[Platform, Other]", "[Other]"));
        assert_files("");
    }

    #[test]
    fn updates_only_the_statuses_key() {
        let dir = repo(CONFIG);
        let p = patch(
            r#"{"name": "In progress", "color": "yellow", "description": "Being \"worked\" on"}"#,
        );
        Config::update_status(&dir.0, None, "doing", &p).unwrap();
        assert_eq!(
            read(&dir),
            "# board settings\nstatuses:   # columns\n  - todo\n  - id: doing\n    name: In progress\n    \
             color: yellow\n    description: \"Being \\\"worked\\\" on\"\n  - done\n\nboards:\n  - id: main\n    path: b\n"
        );
        let s = &Config::load(&dir.0).unwrap().defaults.statuses[1];
        assert_eq!(s.description.as_deref(), Some("Being \"worked\" on"));

        // null removes; the mapping collapses back to the plain id
        let clear = patch(r#"{"name": "doing", "color": null, "description": null}"#);
        Config::update_status(&dir.0, None, "doing", &clear).unwrap();
        assert!(read(&dir).contains("  - todo\n  - doing\n  - done\n"));
    }

    #[test]
    fn rejects_bad_patches() {
        let dir = repo(CONFIG);
        for (id, json) in [
            ("nope", r#"{"name": "x"}"#),
            ("todo", r#"{"name": "  "}"#),
            ("todo", r#"{"color": "teal"}"#),
            ("todo", r##"{"color": "#12345"}"##),
        ] {
            let err = Config::update_status(&dir.0, None, id, &patch(json)).unwrap_err();
            assert!(matches!(err, WriteError::Invalid(_)), "{json}: {err}");
        }
        assert!(serde_json::from_str::<StatusPatch>(r#"{"id": "x"}"#).is_err());
        assert_eq!(read(&dir), CONFIG);
    }

    #[test]
    fn quotes_ambiguous_scalars() {
        assert_eq!(quote("in-progress"), "in-progress");
        assert_eq!(quote("Not started yet"), "Not started yet");
        for (raw, quoted) in [
            ("yes", "\"yes\""),
            ("1.5", "\"1.5\""),
            ("0x2a", "\"0x2a\""),
            ("a: b", "\"a: b\""),
            ("-x", "\"-x\""),
            ("x #y", "\"x #y\""),
        ] {
            assert_eq!(quote(raw), quoted);
        }
    }

    #[test]
    fn refuses_to_overwrite_a_changed_file() {
        let dir = repo(CONFIG);
        let path = dir.0.join(".tasklode/config.yml");
        assert_eq!(
            write_if_unchanged(&path, "something else", "new"),
            Err(WriteError::Conflict(path.clone()))
        );
        assert_eq!(read(&dir), CONFIG);
    }
}

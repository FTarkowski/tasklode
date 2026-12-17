//! Per-member settings kept alongside the shared board configuration.

use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use saphyr::{Scalar, Yaml};
use serde::{Deserialize, Serialize};

use crate::{
    Config, edit,
    settings::{
        WriteError, present, quote, render_string_list, replace_setting, settings_error,
        write_settings_file,
    },
    users::valid_id,
};

const TABLE_FIELDS: &[&str] = &[
    "id",
    "title",
    "area",
    "status",
    "priority",
    "assignees",
    "tags",
    "due",
    "updated",
];
const BOARD_SORT_FIELDS: &[&str] = &["priority", "due", "created", "updated", "id", "title"];
const CARD_FIELDS: &[&str] = &[
    "status",
    "id",
    "area",
    "priority",
    "assignees",
    "tags",
    "due",
    "updated",
    "updated_by",
];

#[derive(Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub theme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub reduce_motion: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub show_avatars: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub card_open: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub shortcuts_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub activity_display: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub show_link_arrows: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub link_arrow_seconds: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub edit_locked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub home_board: Option<Option<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub hidden_columns: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub default_view: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub hidden_fields: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub column_widths: BTreeMap<String, u16>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub table_sort: BTreeMap<String, Option<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub board_sort: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub board_column_sort: BTreeMap<String, BTreeMap<String, Option<String>>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub card_fields: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub table_column_order: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub task_id_display: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub date_format: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub board_column_widths: BTreeMap<String, BTreeMap<String, u16>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub board_fit_columns: BTreeMap<String, bool>,
}

impl Preferences {
    pub fn load(root: &Path, id: &str) -> Result<Self, WriteError> {
        let path = preference_path(root, id)?;
        let text = read(&path)?.unwrap_or_default();
        Self::parse(&text).map_err(|error| settings_error(&path, &error))
    }

    /// Merge the supplied fields and board entries into the latest file.
    pub fn save(self, root: &Path, id: &str) -> Result<Self, WriteError> {
        self.validate()?;
        if let Some(Some(board)) = &self.home_board {
            let config = Config::load(root).map_err(WriteError::File)?;
            if !config.boards.iter().any(|entry| &entry.id == board) {
                return Err(WriteError::Invalid(format!("no board `{board}`")));
            }
        }
        let path = preference_path(root, id)?;
        let before = read(&path)?;
        let mut text = before.clone().unwrap_or_default();
        let mut current = Self::parse(&text).map_err(|error| settings_error(&path, &error))?;

        let mut set = |key, value: String| -> Result<(), WriteError> {
            text = replace_setting(&path, &text, key, &value)?;
            Ok(())
        };
        for (key, value, field) in [
            ("theme", self.theme, &mut current.theme),
            ("style", self.style, &mut current.style),
            ("mode", self.mode, &mut current.mode),
            ("language", self.language, &mut current.language),
            ("date_format", self.date_format, &mut current.date_format),
            ("card_open", self.card_open, &mut current.card_open),
            (
                "activity_display",
                self.activity_display,
                &mut current.activity_display,
            ),
            (
                "task_id_display",
                self.task_id_display,
                &mut current.task_id_display,
            ),
        ] {
            if let Some(value) = value {
                set(key, quote(&value))?;
                *field = Some(value);
            }
        }
        for (key, value, field) in [
            (
                "reduce_motion",
                self.reduce_motion,
                &mut current.reduce_motion,
            ),
            ("show_avatars", self.show_avatars, &mut current.show_avatars),
            (
                "show_link_arrows",
                self.show_link_arrows,
                &mut current.show_link_arrows,
            ),
            ("edit_locked", self.edit_locked, &mut current.edit_locked),
            (
                "shortcuts_enabled",
                self.shortcuts_enabled,
                &mut current.shortcuts_enabled,
            ),
        ] {
            if let Some(value) = value {
                set(key, value.to_string())?;
                *field = Some(value);
            }
        }
        if let Some(seconds) = self.link_arrow_seconds {
            set("link_arrow_seconds", seconds.to_string())?;
            current.link_arrow_seconds = Some(seconds);
        }
        if let Some(board) = self.home_board {
            let value = board.as_deref().map_or_else(|| "null".into(), quote);
            set("home_board", value)?;
            current.home_board = Some(board);
        }
        if !self.default_view.is_empty() {
            current.default_view.extend(self.default_view);
            set(
                "default_view",
                render_map(&current.default_view, |value| quote(value)),
            )?;
        }
        for (key, patch, field) in [
            (
                "hidden_columns",
                self.hidden_columns,
                &mut current.hidden_columns,
            ),
            (
                "hidden_fields",
                self.hidden_fields,
                &mut current.hidden_fields,
            ),
        ] {
            if !patch.is_empty() {
                field.extend(patch);
                set(key, render_map(field, |items| render_string_list(items)))?;
            }
        }
        for (key, value, field) in [
            ("card_fields", self.card_fields, &mut current.card_fields),
            (
                "table_column_order",
                self.table_column_order,
                &mut current.table_column_order,
            ),
        ] {
            if let Some(value) = value {
                set(key, render_string_list(&value))?;
                *field = Some(value);
            }
        }
        if !self.column_widths.is_empty() {
            current.column_widths.extend(self.column_widths);
            set(
                "column_widths",
                render_map(&current.column_widths, u16::to_string),
            )?;
        }
        if !self.board_column_widths.is_empty() {
            for (board, widths) in self.board_column_widths {
                current
                    .board_column_widths
                    .entry(board)
                    .or_default()
                    .extend(widths);
            }
            set(
                "board_column_widths",
                render_map(&current.board_column_widths, |widths| {
                    render_map(widths, u16::to_string)
                }),
            )?;
        }
        if !self.board_fit_columns.is_empty() {
            current.board_fit_columns.extend(self.board_fit_columns);
            set(
                "board_fit_columns",
                render_map(&current.board_fit_columns, bool::to_string),
            )?;
        }
        if !self.table_sort.is_empty() {
            current.table_sort.extend(self.table_sort);
            set(
                "table_sort",
                render_map(&current.table_sort, render_optional_sort),
            )?;
        }
        if !self.board_sort.is_empty() {
            current.board_sort.extend(self.board_sort);
            set(
                "board_sort",
                render_map(&current.board_sort, |sort| quote(sort)),
            )?;
        }
        if !self.board_column_sort.is_empty() {
            for (board, columns) in self.board_column_sort {
                current
                    .board_column_sort
                    .entry(board)
                    .or_default()
                    .extend(columns);
            }
            set(
                "board_column_sort",
                render_map(&current.board_column_sort, |columns| {
                    render_map(columns, render_optional_sort)
                }),
            )?;
        }
        if text != before.as_deref().unwrap_or("") {
            let dir = path.parent().expect("preferences directory");
            fs::create_dir_all(dir).map_err(|error| settings_error(dir, &error))?;
            write_settings_file(&path, before.as_deref(), &text)?;
        }
        Ok(current)
    }

    fn validate(&self) -> Result<(), WriteError> {
        let allowed = |key, value: Option<&str>, values: &[&str]| {
            if value.is_some_and(|value| !values.contains(&value)) {
                Err(WriteError::Invalid(format!(
                    "{key} must be one of {}",
                    values.join(", ")
                )))
            } else {
                Ok(())
            }
        };
        allowed("theme", self.theme.as_deref(), &["tasklode", "github"])?;
        allowed("style", self.style.as_deref(), &["outlined", "elevated"])?;
        allowed("mode", self.mode.as_deref(), &["system", "dark", "light"])?;
        allowed("language", self.language.as_deref(), &["en"])?;
        allowed(
            "date_format",
            self.date_format.as_deref(),
            &["short", "dmy", "mdy"],
        )?;
        allowed(
            "card_open",
            self.card_open.as_deref(),
            &["double_click", "single_click"],
        )?;
        allowed(
            "activity_display",
            self.activity_display.as_deref(),
            &["highlight_and_label", "label", "off"],
        )?;
        allowed(
            "task_id_display",
            self.task_id_display.as_deref(),
            &["short", "full"],
        )?;
        for (key, fields, allowed_fields) in [
            ("card_fields", self.card_fields.as_deref(), CARD_FIELDS),
            (
                "table_column_order",
                self.table_column_order.as_deref(),
                TABLE_FIELDS,
            ),
        ] {
            if let Some(fields) = fields {
                for (index, field) in fields.iter().enumerate() {
                    if !allowed_fields.contains(&field.as_str()) || fields[..index].contains(field)
                    {
                        return Err(WriteError::Invalid(format!(
                            "{key} must list distinct fields from {}",
                            allowed_fields.join(", ")
                        )));
                    }
                }
            }
        }
        if self
            .link_arrow_seconds
            .is_some_and(|seconds| !(1..=30).contains(&seconds))
        {
            return Err(WriteError::Invalid(
                "link_arrow_seconds must be an integer from 1 to 30".into(),
            ));
        }
        for view in self.default_view.values() {
            allowed("default_view", Some(view), &["board", "table"])?;
        }
        for (field, width) in &self.column_widths {
            if !TABLE_FIELDS.contains(&field.as_str()) || !(56..=800).contains(width) {
                return Err(WriteError::Invalid(
                    "column_widths must map table fields to integer widths from 56 to 800 pixels"
                        .into(),
                ));
            }
        }
        if self
            .board_column_widths
            .values()
            .flat_map(|widths| widths.values())
            .any(|width| !(200..=800).contains(width))
        {
            return Err(WriteError::Invalid(
                "board_column_widths must map board and column IDs to integer widths from 200 to 800 pixels".into(),
            ));
        }
        for sort in self.table_sort.values().flatten() {
            if !TABLE_FIELDS.contains(&sort.strip_prefix('-').unwrap_or(sort)) {
                return Err(WriteError::Invalid(
                    "table_sort must map board IDs to table fields, optionally prefixed with '-', or null"
                        .into(),
                ));
            }
        }
        let column_sorts = self.board_column_sort.values().flat_map(|columns| {
            columns
                .values()
                .flatten()
                .map(|sort| ("board_column_sort", sort))
        });
        let board_sorts = self.board_sort.values().map(|sort| ("board_sort", sort));
        for (key, sort) in board_sorts.chain(column_sorts) {
            if sort != "manual"
                && !BOARD_SORT_FIELDS.contains(&sort.strip_prefix('-').unwrap_or(sort))
            {
                return Err(WriteError::Invalid(format!(
                    "invalid sort `{sort}` in `{key}`"
                )));
            }
        }
        Ok(())
    }

    fn parse(text: &str) -> Result<Self, WriteError> {
        let mapping =
            edit::read_mapping(text).map_err(|error| WriteError::Invalid(error.to_string()))?;
        let get = |key: &str| mapping.get(&Yaml::Value(Scalar::String(key.to_owned().into())));
        let invalid = |key| WriteError::Invalid(format!("invalid preference `{key}`"));
        let string = |key| {
            get(key)
                .map(|value| yaml_string(value).ok_or_else(|| invalid(key)))
                .transpose()
        };
        let boolean = |key| {
            get(key)
                .map(|value| match value {
                    Yaml::Value(Scalar::Boolean(value)) => Ok(*value),
                    _ => Err(invalid(key)),
                })
                .transpose()
        };
        let strings = |value: &Yaml| -> Option<Vec<String>> {
            value.as_vec()?.iter().map(yaml_string).collect()
        };
        let list = |key| {
            get(key)
                .map(|value| strings(value).ok_or_else(|| invalid(key)))
                .transpose()
        };
        let prefs = Self {
            theme: string("theme")?,
            style: string("style")?,
            mode: string("mode")?,
            language: string("language")?,
            reduce_motion: boolean("reduce_motion")?,
            show_avatars: boolean("show_avatars")?,
            card_open: string("card_open")?,
            shortcuts_enabled: boolean("shortcuts_enabled")?,
            activity_display: string("activity_display")?,
            show_link_arrows: boolean("show_link_arrows")?,
            link_arrow_seconds: get("link_arrow_seconds")
                .map(|value| match value {
                    Yaml::Value(Scalar::Integer(seconds)) => {
                        u16::try_from(*seconds).map_err(|_| invalid("link_arrow_seconds"))
                    }
                    _ => Err(invalid("link_arrow_seconds")),
                })
                .transpose()?,
            edit_locked: boolean("edit_locked")?,
            home_board: match get("home_board") {
                Some(Yaml::Value(Scalar::Null)) => Some(None),
                _ => string("home_board")?.map(Some),
            },
            default_view: parse_map(get("default_view"), yaml_string)
                .ok_or_else(|| invalid("default_view"))?,
            hidden_columns: parse_map(get("hidden_columns"), strings)
                .ok_or_else(|| invalid("hidden_columns"))?,
            hidden_fields: parse_map(get("hidden_fields"), strings)
                .ok_or_else(|| invalid("hidden_fields"))?,
            column_widths: parse_map(get("column_widths"), |value| match value {
                Yaml::Value(Scalar::Integer(width)) => u16::try_from(*width).ok(),
                _ => None,
            })
            .ok_or_else(|| invalid("column_widths"))?,
            table_sort: parse_map(get("table_sort"), parse_optional_sort)
                .ok_or_else(|| invalid("table_sort"))?,
            board_sort: parse_map(get("board_sort"), yaml_string)
                .ok_or_else(|| invalid("board_sort"))?,
            board_column_sort: parse_map(get("board_column_sort"), |columns| {
                parse_map(Some(columns), parse_optional_sort)
            })
            .ok_or_else(|| invalid("board_column_sort"))?,
            card_fields: list("card_fields")?,
            table_column_order: list("table_column_order")?,
            task_id_display: string("task_id_display")?,
            date_format: string("date_format")?.map(|format| match format.as_str() {
                "numeric" => "dmy".into(),
                _ => format,
            }),
            board_fit_columns: parse_map(get("board_fit_columns"), |value| match value {
                Yaml::Value(Scalar::Boolean(fit)) => Some(*fit),
                _ => None,
            })
            .ok_or_else(|| invalid("board_fit_columns"))?,
            board_column_widths: parse_map(get("board_column_widths"), |columns| {
                parse_map(Some(columns), |value| match value {
                    Yaml::Value(Scalar::Integer(width)) => u16::try_from(*width).ok(),
                    _ => None,
                })
            })
            .ok_or_else(|| invalid("board_column_widths"))?,
        };
        prefs.validate()?;
        Ok(prefs)
    }
}

fn parse_optional_sort(value: &Yaml) -> Option<Option<String>> {
    match value {
        Yaml::Value(Scalar::Null) => Some(None),
        _ => yaml_string(value).map(Some),
    }
}

fn render_optional_sort(sort: &Option<String>) -> String {
    sort.as_deref().map_or_else(|| "null".into(), quote)
}

fn yaml_string(value: &Yaml) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn parse_map<T>(
    node: Option<&Yaml>,
    parse: impl Fn(&Yaml) -> Option<T>,
) -> Option<BTreeMap<String, T>> {
    match node {
        Some(node) => node
            .as_mapping()?
            .iter()
            .map(|(key, value)| Some((yaml_string(key)?, parse(value)?)))
            .collect(),
        None => Some(BTreeMap::new()),
    }
}

fn render_map<T>(map: &BTreeMap<String, T>, render: impl Fn(&T) -> String) -> String {
    let entries: Vec<_> = map
        .iter()
        .map(|(key, value)| format!("{}: {}", quote(key), render(value)))
        .collect();
    format!("{{{}}}", entries.join(", "))
}

pub(crate) fn preference_path(root: &Path, id: &str) -> Result<PathBuf, WriteError> {
    valid_id(id)?;
    let dir = root.join(".tasklode/preferences");
    let path = dir.join(format!("{}.yml", &id[1..]));
    for candidate in [root.join(".tasklode"), dir, path.clone()] {
        match fs::symlink_metadata(&candidate) {
            Ok(meta) if meta.is_symlink() => {
                return Err(settings_error(
                    &candidate,
                    &"preferences cannot use symbolic links",
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(settings_error(&candidate, &error)),
        }
    }
    Ok(path)
}

pub(crate) fn board_rename_changes(
    root: &Path,
    id: &str,
    replacement: &str,
) -> Result<Vec<(PathBuf, String, String)>, WriteError> {
    let dir = root.join(".tasklode/preferences");
    match fs::symlink_metadata(&dir) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Err(settings_error(&dir, &"expected a preferences directory")),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(settings_error(&dir, &error)),
    }
    let mut changes = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|error| settings_error(&dir, &error))? {
        let path = entry.map_err(|error| settings_error(&dir, &error))?.path();
        if path.extension().is_none_or(|ext| ext != "yml") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        let member = format!("@{name}");
        if valid_id(&member).is_err() {
            continue;
        }
        let path = preference_path(root, &member)?;
        let text = crate::settings::read_settings(&path)?;
        let yaml = edit::read_mapping(&text).map_err(|error| settings_error(&path, &error))?;
        let mut new = text.clone();
        let rename = |map: &mut saphyr::Mapping, old: &str, next: &str| {
            let Some(value) = map.remove(&Yaml::Value(Scalar::String(old.to_owned().into())))
            else {
                return false;
            };
            map.insert(Yaml::Value(Scalar::String(next.to_owned().into())), value);
            true
        };
        for key in [
            "default_view",
            "hidden_columns",
            "hidden_fields",
            "table_sort",
            "board_sort",
            "board_column_sort",
            "board_column_widths",
            "board_fit_columns",
        ] {
            let Some(mut map) = yaml
                .get(&edit::yaml_key(key))
                .and_then(Yaml::as_mapping)
                .cloned()
            else {
                continue;
            };
            let changed = if key == "hidden_fields" {
                let changes = ["board", "table"].map(|view| {
                    rename(
                        &mut map,
                        &format!("{view}:{id}"),
                        &format!("{view}:{replacement}"),
                    )
                });
                changes.contains(&true)
            } else {
                rename(&mut map, id, replacement)
            };
            if changed {
                new = crate::board_settings::replace_node(&path, &new, key, Yaml::Mapping(map))?;
            }
        }
        if yaml
            .get(&edit::yaml_key("home_board"))
            .and_then(Yaml::as_str)
            == Some(id)
        {
            new = replace_setting(&path, &new, "home_board", &quote(replacement))?;
        }
        drop(yaml);
        if new != text {
            changes.push((path, text, new));
        }
    }
    changes.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(changes)
}

pub(crate) fn move_file(root: &Path, id: &str, replacement: &str) -> Result<(), WriteError> {
    let path = preference_path(root, id)?;
    let source = match fs::symlink_metadata(&path) {
        Ok(source) => source,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(settings_error(&path, &error)),
    };
    if !source.is_file() {
        return Err(settings_error(&path, &"expected a preferences file"));
    }
    let next = preference_path(root, replacement)?;
    // Reserve the same temporary path used by preference writes in other processes.
    let tmp = path.with_extension("tasklode-tmp");
    let guard = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|error| settings_error(&path, &error))?;
    let result = fs::hard_link(&path, &next)
        .map_err(|error| {
            if error.kind() == ErrorKind::AlreadyExists {
                WriteError::Conflict(next.clone())
            } else {
                settings_error(&next, &error)
            }
        })
        .and_then(|()| {
            fs::remove_file(&path).map_err(|error| match fs::remove_file(&next) {
                Ok(()) => settings_error(&path, &error),
                Err(rollback) => settings_error(
                    &path,
                    &format!(
                        "{error}; could not roll back {}: {rollback}",
                        next.display()
                    ),
                ),
            })
        });
    drop(guard);
    let _ = fs::remove_file(tmp);
    result
}

fn read(path: &Path) -> Result<Option<String>, WriteError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(settings_error(path, &error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_arrow_preferences_preserve_other_settings() {
        let root = crate::tempdir::Dir::new();
        let path = preference_path(&root.0, "@sample").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let initial =
            "# Personal\r\nunknown: keep # preserve\r\nshow_link_arrows: true # board only\r\n";
        fs::write(&path, initial).unwrap();
        let patch: Preferences =
            serde_json::from_str(r#"{"show_link_arrows":false,"link_arrow_seconds":9}"#).unwrap();
        let saved = patch.save(&root.0, "@sample").unwrap();
        assert_eq!(Preferences::load(&root.0, "@sample").unwrap(), saved);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!(
                "{}link_arrow_seconds: 9\r\n",
                initial.replace("true", "false")
            )
        );
        assert!(Preferences::parse("link_arrow_seconds: 0").is_err());
        assert!(Preferences::parse("link_arrow_seconds: 31").is_err());
    }

    #[test]
    fn avatar_preferences_are_optional_booleans() {
        let root = crate::tempdir::Dir::new();
        let path = preference_path(&root.0, "@sample").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let initial = "# Personal\r\nunknown: keep # preserve\r\n";
        fs::write(&path, initial).unwrap();
        assert_eq!(
            Preferences::load(&root.0, "@sample").unwrap().show_avatars,
            None
        );
        for value in [true, false] {
            let patch: Preferences =
                serde_json::from_value(serde_json::json!({"show_avatars": value})).unwrap();
            patch.save(&root.0, "@sample").unwrap();
            assert_eq!(
                Preferences::load(&root.0, "@sample").unwrap().show_avatars,
                Some(value)
            );
            assert_eq!(
                fs::read_to_string(&path).unwrap(),
                format!("{initial}show_avatars: {value}\r\n")
            );
        }
        for value in ["null", "\"true\"", "1"] {
            assert!(Preferences::parse(&format!("show_avatars: {value}")).is_err());
            assert!(
                serde_json::from_str::<Preferences>(&format!(r#"{{"show_avatars": {value}}}"#))
                    .is_err()
            );
        }
    }

    #[test]
    fn interaction_preferences_round_trip_and_merge() {
        let root = crate::tempdir::Dir::new();
        let path = preference_path(&root.0, "@sample").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let initial = "# personal\r\ncard_open: double_click # pointer\r\nunknown: [one, two]\r\n";
        fs::write(&path, initial).unwrap();
        let patch: Preferences = serde_json::from_str(
            r#"{"card_open":"single_click","shortcuts_enabled":false,"activity_display":"label"}"#,
        )
        .unwrap();
        let saved = patch.save(&root.0, "@sample").unwrap();
        assert_eq!(Preferences::load(&root.0, "@sample").unwrap(), saved);
        assert_eq!(
            serde_json::to_value(&saved).unwrap(),
            serde_json::json!({
                "card_open": "single_click", "shortcuts_enabled": false, "activity_display": "label"
            }),
        );
        let expected = "# personal\r\ncard_open: single_click # pointer\r\nunknown: [one, two]\r\nactivity_display: label\r\nshortcuts_enabled: false\r\n";
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);

        for request in [
            r#"{"card_open":"hover"}"#,
            r#"{"activity_display":"blink"}"#,
        ] {
            let patch: Preferences = serde_json::from_str(request).unwrap();
            assert!(matches!(
                patch.save(&root.0, "@sample"),
                Err(WriteError::Invalid(_))
            ));
        }
        for request in [
            r#"{"card_open":null}"#,
            r#"{"shortcuts_enabled":"false"}"#,
            r#"{"activity_display":false}"#,
        ] {
            assert!(serde_json::from_str::<Preferences>(request).is_err());
        }
        for yaml in [
            "card_open: hover",
            "shortcuts_enabled: \"false\"",
            "activity_display: blink",
        ] {
            assert!(Preferences::parse(yaml).is_err());
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);

        let patch: Preferences = serde_json::from_str(r#"{"activity_display":"off"}"#).unwrap();
        let updated = patch.save(&root.0, "@sample").unwrap();
        assert_eq!(Preferences::load(&root.0, "@sample").unwrap(), updated);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            expected.replace("activity_display: label", "activity_display: \"off\"")
        );
    }

    #[test]
    fn field_preferences_round_trip_in_order_and_reject_invalid_patches() {
        let root = crate::tempdir::Dir::new();
        let path = preference_path(&root.0, "@sample").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "# personal\r\ncard_fields: [status, area, id] # layout\r\nunknown: [one, two]\r\n",
        )
        .unwrap();
        let patch = Preferences {
            card_fields: Some(vec!["updated_by".into(), "id".into(), "status".into()]),
            table_column_order: Some(vec!["due".into(), "title".into()]),
            task_id_display: Some("full".into()),
            ..Preferences::default()
        };
        let saved = patch.save(&root.0, "@sample").unwrap();
        assert_eq!(Preferences::load(&root.0, "@sample").unwrap(), saved);
        let expected = "# personal\r\ncard_fields: [updated_by, id, status] # layout\r\nunknown: [one, two]\r\ntask_id_display: full\r\ntable_column_order: [due, title]\r\n";
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);

        for patch in [
            Preferences {
                card_fields: Some(vec!["id".into(), "id".into()]),
                ..Preferences::default()
            },
            Preferences {
                card_fields: Some(vec!["title".into()]),
                ..Preferences::default()
            },
            Preferences {
                table_column_order: Some(vec!["updated_by".into()]),
                ..Preferences::default()
            },
            Preferences {
                table_column_order: Some(vec!["title".into(), "title".into()]),
                ..Preferences::default()
            },
            Preferences {
                task_id_display: Some("number".into()),
                ..Preferences::default()
            },
        ] {
            assert!(patch.save(&root.0, "@sample").is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        }
        for text in [
            "card_fields: null",
            "card_fields: [status, 2]",
            "table_column_order: title",
            "task_id_display: long",
        ] {
            assert!(Preferences::parse(text).is_err());
        }
        let saved = Preferences {
            card_fields: Some(vec![]),
            ..Preferences::default()
        }
        .save(&root.0, "@sample")
        .unwrap();
        assert_eq!(saved.card_fields, Some(vec![]));
        assert_eq!(Preferences::load(&root.0, "@sample").unwrap(), saved);
    }

    #[test]
    fn preferences_keep_exact_text_and_merge_board_entries() {
        let root = crate::tempdir::Dir::new();
        let path = preference_path(&root.0, "@sample").unwrap();
        assert_eq!(
            Preferences::load(&root.0, "@sample").unwrap(),
            Preferences::default()
        );
        let initial = "# personal\r\ntheme: tasklode # selected\r\nunknown: {a: [1, 2]}\r\ndefault_view: {main: table}\r\n";
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, initial).unwrap();
        let update = Preferences {
            theme: Some("github".into()),
            reduce_motion: Some(true),
            default_view: BTreeMap::from([("other".into(), "board".into())]),
            ..Preferences::default()
        };
        let saved = update.save(&root.0, "@sample").unwrap();
        let expected = "# personal\r\ntheme: github # selected\r\nunknown: {a: [1, 2]}\r\ndefault_view: {main: table, other: board}\r\nreduce_motion: true\r\n";
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        assert_eq!(Preferences::load(&root.0, "@sample").unwrap(), saved);
        assert!(Preferences::load(&root.0, "@../sample").is_err());
        assert!(
            Preferences {
                theme: Some("invalid".into()),
                ..Preferences::default()
            }
            .save(&root.0, "@sample")
            .is_err()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
    }

    #[test]
    fn home_board_patches_keep_other_settings_and_allow_clearing() {
        let root = crate::tempdir::Dir::new();
        let path = preference_path(&root.0, "@sample").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            root.0.join(".tasklode/config.yml"),
            "statuses: [todo]\nboards: [{id: main, path: notes}]\n",
        )
        .unwrap();
        let initial =
            "# personal\r\nhome_board: removed # open this first\r\nunknown: [one, two]\r\n";
        fs::write(&path, initial).unwrap();
        let patch = |board: Option<&str>| Preferences {
            home_board: Some(board.map(str::to_owned)),
            ..Preferences::default()
        };
        assert_eq!(
            Preferences::load(&root.0, "@sample").unwrap(),
            patch(Some("removed"))
        );
        assert!(patch(Some("unknown")).save(&root.0, "@sample").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), initial);

        assert_eq!(
            patch(Some("main")).save(&root.0, "@sample").unwrap(),
            patch(Some("main"))
        );
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            initial.replace("removed", "main")
        );

        assert_eq!(patch(None).save(&root.0, "@sample").unwrap(), patch(None));
        assert_eq!(Preferences::load(&root.0, "@sample").unwrap(), patch(None));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            initial.replace("removed", "null")
        );
    }

    #[test]
    fn date_format_preserves_other_preferences() {
        let root = crate::tempdir::Dir::new();
        let path = preference_path(&root.0, "@sample").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let initial = "# Personal\r\nunknown: keep\r\ndate_format: numeric # dates\r\n";
        fs::write(&path, initial).unwrap();

        assert_eq!(
            Preferences::load(&root.0, "@sample")
                .unwrap()
                .date_format
                .as_deref(),
            Some("dmy")
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), initial);

        for format in ["mdy", "dmy", "short"] {
            let patch = Preferences {
                date_format: Some(format.into()),
                ..Preferences::default()
            };
            let saved = patch.save(&root.0, "@sample").unwrap();
            assert_eq!(Preferences::load(&root.0, "@sample").unwrap(), saved);
            assert_eq!(saved.date_format.as_deref(), Some(format));
            assert_eq!(
                fs::read_to_string(&path).unwrap(),
                initial.replace("numeric", format)
            );
        }
        assert!(Preferences::parse("date_format: long").is_err());
    }

    #[test]
    fn board_column_width_patches_merge_and_preserve_other_preferences() {
        let root = crate::tempdir::Dir::new();
        let path = preference_path(&root.0, "@sample").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let initial = "# Personal\r\nboard_column_widths: {main: {done: 420}, other: {todo: 500}} # widths\r\nunknown: keep\r\n";
        fs::write(&path, initial).unwrap();

        let patch: Preferences =
            serde_json::from_str(r#"{"board_column_widths":{"main":{"todo":200}}}"#).unwrap();
        let saved = patch.save(&root.0, "@sample").unwrap();
        assert_eq!(Preferences::load(&root.0, "@sample").unwrap(), saved);
        assert_eq!(saved.board_column_widths["main"]["todo"], 200);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            initial.replace("done: 420", "done: 420, todo: 200")
        );
        assert!(Preferences::parse("board_column_widths: {main: {todo: 199}}").is_err());
        assert!(Preferences::parse("board_column_widths: {main: {todo: 801}}").is_err());
        assert!(Preferences::parse("board_column_widths: {main: {todo: 200.5}}").is_err());
    }

    #[test]
    fn fit_columns_round_trips_with_manual_widths() {
        let root = crate::tempdir::Dir::new();
        let path = preference_path(&root.0, "@sample").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let initial = "# Personal\r\nboard_fit_columns: {main: true, other: true} # fit\r\nboard_column_widths: {main: {todo: 400}} # widths\r\nunknown: keep\r\n";
        fs::write(&path, initial).unwrap();

        let patch: Preferences = serde_json::from_str(
            r#"{"board_fit_columns":{"main":false},"board_column_widths":{"main":{"todo":450}}}"#,
        )
        .unwrap();
        let saved = patch.save(&root.0, "@sample").unwrap();
        assert_eq!(Preferences::load(&root.0, "@sample").unwrap(), saved);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            initial
                .replace("main: true", "main: false")
                .replace("400", "450")
        );
        assert!(Preferences::parse("board_fit_columns: {main: 1}").is_err());
    }

    #[test]
    fn column_width_patches_merge_and_preserve_other_preferences() {
        let root = crate::tempdir::Dir::new();
        let path = preference_path(&root.0, "@sample").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "# personal\r\ncolumn_widths: {title: 240} # pixels\r\nunknown: [one, two]\r\n",
        )
        .unwrap();

        let patch = |field: &str, width| Preferences {
            column_widths: BTreeMap::from([(field.into(), width)]),
            ..Preferences::default()
        };
        let saved = patch("tags", 56).save(&root.0, "@sample").unwrap();
        assert_eq!(
            saved.column_widths,
            BTreeMap::from([("tags".into(), 56), ("title".into(), 240)])
        );
        assert_eq!(Preferences::load(&root.0, "@sample").unwrap(), saved);
        assert!(patch("tags", 55).save(&root.0, "@sample").is_err());
        assert!(patch("title", 801).save(&root.0, "@sample").is_err());
        assert!(patch("unavailable", 80).save(&root.0, "@sample").is_err());
        assert!(Preferences::parse("column_widths: {title: 80.5}").is_err());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "# personal\r\ncolumn_widths: {tags: 56, title: 240} # pixels\r\nunknown: [one, two]\r\n"
        );
    }

    #[test]
    fn board_sort_patches_merge_and_preserve_other_preferences() {
        let root = crate::tempdir::Dir::new();
        let path = preference_path(&root.0, "@sample").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let initial = "# personal\r\nboard_sort: {main: priority} # sort\r\nboard_column_sort: {main: {todo: manual, done: \"-created\"}}\r\ntable_sort: {main: title}\r\nunknown: [one, two]\r\n";
        fs::write(&path, initial).unwrap();

        let patch: Preferences = serde_json::from_str(
            r#"{"board_sort":{"other":"-updated"},"board_column_sort":{"main":{"todo":null},"other":{"todo":"due"}}}"#,
        )
        .unwrap();
        let saved = patch.save(&root.0, "@sample").unwrap();
        assert_eq!(Preferences::load(&root.0, "@sample").unwrap(), saved);
        let expected = initial
            .replace("main: priority", "main: priority, other: \"-updated\"")
            .replace(
                "todo: manual, done: \"-created\"",
                "done: \"-created\", todo: null",
            )
            .replace("todo: null}}", "todo: null}, other: {todo: due}}");
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);

        let invalid: Preferences =
            serde_json::from_str(r#"{"board_column_sort":{"main":{"todo":"-manual"}}}"#).unwrap();
        assert!(invalid.save(&root.0, "@sample").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        assert!(Preferences::parse("board_sort: {main: null}").is_err());
        assert!(Preferences::parse("board_column_sort: {main: {todo: false}}").is_err());
    }

    #[test]
    fn table_sort_patches_merge_and_preserve_other_preferences() {
        let root = crate::tempdir::Dir::new();
        let path = preference_path(&root.0, "@sample").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "# personal\r\ntheme: github\r\ntable_sort: {main: title} # sort\r\nunknown: [one, two]\r\n",
        )
        .unwrap();

        let patch = |board: &str, sort: Option<&str>| Preferences {
            table_sort: BTreeMap::from([(board.into(), sort.map(str::to_owned))]),
            ..Preferences::default()
        };
        patch("other", Some("-due"))
            .save(&root.0, "@sample")
            .unwrap();
        let saved = patch("main", None).save(&root.0, "@sample").unwrap();
        assert_eq!(
            saved.table_sort,
            BTreeMap::from([("main".into(), None), ("other".into(), Some("-due".into()))])
        );
        assert_eq!(Preferences::load(&root.0, "@sample").unwrap(), saved);
        assert!(
            patch("main", Some("--title"))
                .save(&root.0, "@sample")
                .is_err()
        );
        assert!(Preferences::parse("table_sort: {main: false}").is_err());
        assert!(Preferences::parse("table_sort: {main: unknown}").is_err());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "# personal\r\ntheme: github\r\ntable_sort: {main: null, other: \"-due\"} # sort\r\nunknown: [one, two]\r\n"
        );
    }
}

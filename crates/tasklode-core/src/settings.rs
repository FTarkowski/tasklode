//! Changing board settings in `.tasklode/config.yml`.

use std::fs;
use std::io::Write;
use std::path::Path;

use serde::Deserialize;

use crate::board::{Config, Status, valid_color};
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
}

// Tells a field sent as `null` (Some(None)) apart from a missing field (None).
fn present<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(d).map(Some)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsError {
    /// The request is not valid (unknown status, bad color, empty name, ...).
    Invalid(String),
    /// The file changed on disk while it was being updated; try again.
    Conflict,
    /// The file cannot be read, parsed, edited safely or written.
    File(String),
}

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(m) | Self::File(m) => f.write_str(m),
            Self::Conflict => f.write_str("config.yml changed on disk; reload and try again"),
        }
    }
}

impl std::error::Error for SettingsError {}

const NAME_MAX: usize = 60;
const DESCRIPTION_MAX: usize = 500;

impl Config {
    /// Apply `patch` to status `id` and rewrite only the `statuses` key.
    pub fn update_status(root: &Path, id: &str, patch: &StatusPatch) -> Result<(), SettingsError> {
        let path = root.join(".tasklode/config.yml");
        let file_err =
            |e: &dyn std::fmt::Display| SettingsError::File(format!("{}: {e}", path.display()));
        let text = fs::read_to_string(&path).map_err(|e| file_err(&e))?;
        let mut config = Config::parse(&text).map_err(|e| file_err(&e))?;
        let status = config
            .statuses
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or_else(|| SettingsError::Invalid(format!("no status `{id}`")))?;
        apply_patch(status, patch)?;

        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let value = render_statuses(&config.statuses);
        let new = edit::apply(
            &text,
            Edit::Set {
                key: "statuses",
                value: &value,
            },
            eol,
        )
        .map_err(|e| file_err(&e))?;
        write_if_unchanged(&path, &text, &new)
    }
}

fn apply_patch(status: &mut Status, patch: &StatusPatch) -> Result<(), SettingsError> {
    let invalid = |m: &str| Err(SettingsError::Invalid(m.into()));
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
    Ok(())
}

/// Block list; plain ids for statuses without settings, mappings otherwise.
fn render_statuses(statuses: &[Status]) -> String {
    let mut out = String::new();
    for s in statuses {
        if s.name == s.id && s.color.is_none() && s.description.is_none() {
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
    }
    out
}

/// Plain scalar when it is unambiguous, otherwise a double-quoted YAML string.
fn quote(s: &str) -> String {
    // Letters, digits, spaces and `-_.` need no quotes, unless the text starts
    // with `-`, ends with a space or reads as a bool, null or number.
    let plain = s.starts_with(|c: char| c.is_alphanumeric())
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
// shortcut: a write between the re-read and the rename is still lost; the server is the only writer, so this only matters for edits outside Tasklode.
pub(crate) fn write_if_unchanged(
    path: &Path,
    expected: &str,
    new: &str,
) -> Result<(), SettingsError> {
    let file_err = |e: std::io::Error| SettingsError::File(format!("{}: {e}", path.display()));
    if fs::read_to_string(path).map_err(file_err)? != expected {
        return Err(SettingsError::Conflict);
    }
    let tmp = path.with_extension("yml.tasklode-tmp");
    let mut f = fs::File::create(&tmp).map_err(file_err)?;
    f.write_all(new.as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(file_err)?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        file_err(e)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn updates_only_the_statuses_key() {
        let dir = repo(CONFIG);
        let p = patch(
            r#"{"name": "In progress", "color": "yellow", "description": "Being \"worked\" on"}"#,
        );
        Config::update_status(&dir.0, "doing", &p).unwrap();
        assert_eq!(
            read(&dir),
            "# board settings\nstatuses:   # columns\n  - todo\n  - id: doing\n    name: In progress\n    \
             color: yellow\n    description: \"Being \\\"worked\\\" on\"\n  - done\n\nboards:\n  - id: main\n    path: b\n"
        );
        let s = &Config::load(&dir.0).unwrap().statuses[1];
        assert_eq!(s.description.as_deref(), Some("Being \"worked\" on"));

        // null removes; the mapping collapses back to the plain id
        let clear = patch(r#"{"name": "doing", "color": null, "description": null}"#);
        Config::update_status(&dir.0, "doing", &clear).unwrap();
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
            let err = Config::update_status(&dir.0, id, &patch(json)).unwrap_err();
            assert!(matches!(err, SettingsError::Invalid(_)), "{json}: {err}");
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
            Err(SettingsError::Conflict)
        );
        assert_eq!(read(&dir), CONFIG);
    }

    /// Minimal temporary directory removed on drop (no extra dependency).
    mod tempdir {
        pub struct Dir(pub std::path::PathBuf);
        impl Dir {
            pub fn new() -> Self {
                use std::sync::atomic::{AtomicU32, Ordering};
                static N: AtomicU32 = AtomicU32::new(0);
                let n = N.fetch_add(1, Ordering::Relaxed);
                let p =
                    std::env::temp_dir().join(format!("tasklode-test-{}-{n}", std::process::id()));
                std::fs::create_dir_all(&p).unwrap();
                Self(p)
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }
}

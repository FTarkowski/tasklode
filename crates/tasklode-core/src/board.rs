//! Reading a repository: `.tasklode/config.yml` and the task files of a board.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use saphyr::{LoadableYamlNode, Scalar, Yaml};
use serde::Serialize;

use crate::TaskFile;

/// The parts of `.tasklode/config.yml` the board needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Columns in board order.
    pub statuses: Vec<Status>,
    pub boards: Vec<BoardDef>,
    /// Frontmatter key holding the column (`fields.status`, default `task_status`).
    pub status_field: String,
    /// Prefix of new task IDs (`id_prefix`, default `TL`).
    pub id_prefix: String,
    /// Allowed priorities, highest first; empty means any.
    pub priorities: Vec<String>,
}

/// A human or agent from `.tasklode/users.yml`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct User {
    pub id: String,
    pub kind: String,
}

/// One column. In `config.yml` a status is either its id or a mapping with
/// `id` and optional `name`, `color` and `description`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Status {
    /// Value stored in task files; never changes when the column is renamed.
    pub id: String,
    /// Label shown on the board; defaults to `id`.
    pub name: String,
    /// A palette name (see [`COLORS`]) or `#rrggbb`.
    pub color: Option<String>,
    pub description: Option<String>,
    /// Work-in-progress limit shown on the column.
    pub limit: Option<u32>,
}

/// Named colors; each theme of the web UI defines its own shade.
pub const COLORS: [&str; 8] = [
    "gray", "blue", "green", "yellow", "orange", "red", "pink", "purple",
];

pub(crate) fn valid_color(color: &str) -> bool {
    COLORS.contains(&color)
        || (color.len() == 7
            && color.starts_with('#')
            && color[1..].bytes().all(|b| b.is_ascii_hexdigit()))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BoardDef {
    pub id: String,
    /// Folder of task files, relative to the repository root.
    #[serde(skip)]
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Board {
    pub id: String,
    pub columns: Vec<Status>,
    pub priorities: Vec<String>,
    pub users: Vec<User>,
    /// Sorted by column order, then rank, then ID number; archived tasks left out.
    pub cards: Vec<Card>,
    pub invalid: Vec<Invalid>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    /// Repository-relative path with `/` separators.
    pub path: String,
    pub id: String,
    pub title: String,
    pub status: String,
    pub assignees: Vec<String>,
    pub priority: Option<String>,
    pub tags: Vec<String>,
    pub due: Option<String>,
    pub rank: Option<String>,
    #[serde(skip)]
    pub archived: bool,
}

/// A task file the board cannot use; shown with the reason, read-only.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Invalid {
    pub path: String,
    pub error: String,
}

impl Config {
    pub fn load(root: &Path) -> Result<Self, String> {
        let path = root.join(".tasklode/config.yml");
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let docs = Yaml::load_from_str(text).map_err(|e| e.to_string())?;
        let doc = docs.first().ok_or("empty file")?;
        let statuses = get(doc, "statuses")
            .and_then(Yaml::as_vec)
            .ok_or("`statuses` must be a list")?
            .iter()
            .map(status)
            .collect::<Result<Vec<_>, _>>()?;
        if statuses.is_empty() {
            return Err("`statuses` is empty".into());
        }
        for (i, s) in statuses.iter().enumerate() {
            if statuses[..i].iter().any(|x| x.id == s.id) {
                return Err(format!("status `{}` is listed twice", s.id));
            }
        }
        let boards = get(doc, "boards")
            .and_then(Yaml::as_vec)
            .ok_or("`boards` must be a list")?
            .iter()
            .map(|b| match (text_of(b, "id"), text_of(b, "path")) {
                (Some(id), Some(path)) => Ok(BoardDef {
                    id,
                    path: path.into(),
                }),
                _ => Err("each board needs `id` and `path`".to_string()),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let status_field = get(doc, "fields")
            .and_then(|f| text_of(f, "status"))
            .unwrap_or_else(|| "task_status".into());
        let priorities = match get(doc, "priorities") {
            None => Vec::new(),
            v => strings(v).ok_or("`priorities` must be a list")?,
        };
        Ok(Self {
            statuses,
            boards,
            status_field,
            id_prefix: text_of(doc, "id_prefix").unwrap_or_else(|| "TL".into()),
            priorities,
        })
    }

    /// Every task file of a board, archived ones included, before duplicate checks.
    pub(crate) fn read_board(&self, root: &Path, def: &BoardDef) -> (Vec<Card>, Vec<Invalid>) {
        let mut cards = Vec::new();
        let mut invalid = Vec::new();
        // A missing or unreadable folder is an empty board, not an error.
        let mut paths: Vec<PathBuf> = fs::read_dir(root.join(&def.path))
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "md") && p.is_file())
            .collect();
        paths.sort();
        for path in paths {
            let rel = def.path.join(path.file_name().unwrap_or_default());
            let rel = rel
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/");
            match fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| self.card(rel.clone(), &text))
            {
                Ok(card) => cards.push(card),
                Err(error) => invalid.push(Invalid { path: rel, error }),
            }
        }
        (cards, invalid)
    }

    pub fn load_board(&self, root: &Path, id: &str) -> Option<Board> {
        let def = self.boards.iter().find(|b| b.id == id)?;
        let (cards, mut invalid) = self.read_board(root, def);

        // Every file sharing an ID is invalid until the duplicate is renumbered.
        let mut seen: HashMap<String, usize> = HashMap::new();
        for card in &cards {
            *seen.entry(card.id.clone()).or_default() += 1;
        }
        let (dupes, mut cards): (Vec<_>, Vec<_>) = cards.into_iter().partition(|c| seen[&c.id] > 1);
        invalid.extend(dupes.into_iter().map(|c| Invalid {
            error: format!("duplicate ID {}", c.id),
            path: c.path,
        }));
        invalid.sort_by(|a, b| a.path.cmp(&b.path));
        cards.retain(|c| !c.archived);

        let column = |s: &str| self.statuses.iter().position(|x| x.id == s);
        cards.sort_by_cached_key(|c| {
            (
                column(&c.status),
                c.rank.is_none(),
                c.rank.clone(),
                id_number(&c.id),
                c.id.clone(),
            )
        });
        let (users, users_error) = load_users(root);
        invalid.extend(users_error);
        Some(Board {
            id: def.id.clone(),
            columns: self.statuses.clone(),
            priorities: self.priorities.clone(),
            users,
            cards,
            invalid,
        })
    }

    pub(crate) fn card(&self, path: String, text: &str) -> Result<Card, String> {
        let file = TaskFile::parse(text).map_err(|e| e.to_string())?;
        self.card_with_dates(path, &file).map(|(card, _, _)| card)
    }

    pub(crate) fn card_with_dates(
        &self,
        path: String,
        file: &TaskFile,
    ) -> Result<(Card, String, Option<String>), String> {
        let docs = Yaml::load_from_str(file.frontmatter()).map_err(|e| e.to_string())?;
        let doc = docs
            .first()
            .filter(|d| d.is_mapping())
            .ok_or("frontmatter is not a mapping")?;
        if text_of(doc, "type").as_deref() != Some("task") {
            return Err("`type` must be `task`".into());
        }
        let required = |key: &str| text_of(doc, key).ok_or(format!("missing `{key}`"));
        let status = required(&self.status_field)?;
        if !self.statuses.iter().any(|s| s.id == status) {
            return Err(format!("unknown status `{status}`"));
        }
        let created = required("created")?;
        let list = |key: &str| match get(doc, key) {
            None => Ok(Vec::new()),
            Some(v) => strings(Some(v)).ok_or(format!("`{key}` must be a list of strings")),
        };
        let card = Card {
            path,
            id: required("id")?,
            title: required("title")?,
            status,
            assignees: list("assignees")?,
            priority: text_of(doc, "priority"),
            tags: list("tags")?,
            due: text_of(doc, "due"),
            rank: text_of(doc, "rank"),
            archived: text_of(doc, "archived").as_deref() == Some("true"),
        };
        Ok((card, created, text_of(doc, "updated")))
    }
}

/// `.tasklode/users.yml`; a missing file means no users.
pub(crate) fn load_users(root: &Path) -> (Vec<User>, Option<Invalid>) {
    let rel = ".tasklode/users.yml";
    let Ok(text) = fs::read_to_string(root.join(rel)) else {
        return (Vec::new(), None);
    };
    let parsed = Yaml::load_from_str(&text)
        .map_err(|e| e.to_string())
        .and_then(|docs| {
            let list = docs
                .first()
                .and_then(|d| get(d, "users"))
                .and_then(Yaml::as_vec);
            list.ok_or("`users` must be a list".to_string())?
                .iter()
                .map(|u| match (text_of(u, "id"), text_of(u, "kind")) {
                    (Some(id), Some(kind)) => Ok(User { id, kind }),
                    _ => Err("each user needs `id` and `kind`".to_string()),
                })
                .collect()
        });
    match parsed {
        Ok(users) => (users, None),
        Err(error) => (
            Vec::new(),
            Some(Invalid {
                path: rel.into(),
                error,
            }),
        ),
    }
}

fn status(v: &Yaml) -> Result<Status, String> {
    let (id, name, color, description, limit) = if v.is_mapping() {
        let id = text_of(v, "id").ok_or("each status mapping needs `id`")?;
        let limit = match text_of(v, "limit") {
            None => None,
            Some(l) => Some(
                l.parse::<u32>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or(format!("status `{id}`: `limit` must be a positive number"))?,
            ),
        };
        let (name, color, description) = (
            text_of(v, "name"),
            text_of(v, "color"),
            text_of(v, "description"),
        );
        (id, name, color, description, limit)
    } else {
        let id = scalar(v).ok_or("a status must be text or a mapping")?;
        (id, None, None, None, None)
    };
    if let Some(c) = color.as_deref().filter(|c| !valid_color(c)) {
        return Err(format!("status `{id}`: unknown color `{c}`"));
    }
    Ok(Status {
        name: name.unwrap_or_else(|| id.clone()),
        id,
        color,
        description,
        limit,
    })
}

fn get<'a, 'b>(doc: &'a Yaml<'b>, key: &str) -> Option<&'a Yaml<'b>> {
    doc.as_mapping_get(key).filter(|v| !v.is_null())
}

/// A scalar as text; numbers and dates are kept as written.
fn text_of(doc: &Yaml, key: &str) -> Option<String> {
    scalar(get(doc, key)?)
}

fn scalar(v: &Yaml) -> Option<String> {
    match v {
        Yaml::Value(Scalar::String(s)) => Some(s.to_string()),
        Yaml::Value(Scalar::Integer(n)) => Some(n.to_string()),
        Yaml::Value(Scalar::FloatingPoint(n)) => Some(n.to_string()),
        Yaml::Value(Scalar::Boolean(b)) => Some(b.to_string()),
        Yaml::Representation(raw, ..) => Some(raw.to_string()),
        _ => None,
    }
}

fn strings(v: Option<&Yaml>) -> Option<Vec<String>> {
    v?.as_vec()?.iter().map(scalar).collect()
}

fn id_number(id: &str) -> u64 {
    id.rsplit('-')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "statuses: [todo, done]\nboards:\n  - id: main\n    path: b\n";

    fn card(text: &str) -> Result<Card, String> {
        Config::parse(CONFIG).unwrap().card("x.md".into(), text)
    }

    #[test]
    fn parses_config_with_default_status_field() {
        let c = Config::parse(CONFIG).unwrap();
        let ids: Vec<_> = c.statuses.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["todo", "done"]);
        assert_eq!(c.statuses[0].name, "todo");
        assert_eq!(c.boards[0].path, PathBuf::from("b"));
        assert_eq!(c.status_field, "task_status");
        let mapped = format!("{CONFIG}fields:\n  status: state\n");
        assert_eq!(Config::parse(&mapped).unwrap().status_field, "state");
        assert!(Config::parse("boards: []").is_err());
    }

    #[test]
    fn parses_status_mappings() {
        let c = Config::parse(
            "statuses:\n  - todo\n  - id: doing\n    name: In progress\n    color: \"#E5A50A\"\n\
             \x20   description: Being worked on\nboards: []\n",
        )
        .unwrap();
        let s = &c.statuses[1];
        assert_eq!((s.id.as_str(), s.name.as_str()), ("doing", "In progress"));
        assert_eq!(s.color.as_deref(), Some("#E5A50A"));
        assert_eq!(s.description.as_deref(), Some("Being worked on"));
        for bad in [
            "statuses: [{id: a, color: teal}]\nboards: []",
            "statuses: [a, a]\nboards: []",
            "statuses: [{name: x}]\nboards: []",
        ] {
            assert!(Config::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reads_card_fields() {
        let c = card(
            "---\ntype: task\nid: TL-2\ntitle: \"Hi\"\ntask_status: todo\nassignees: [\"@a\"]\n\
             tags:\n  - x\ndue: 2026-12-20\ncreated: 2026-12-10\n---\n",
        )
        .unwrap();
        assert_eq!((c.id.as_str(), c.title.as_str()), ("TL-2", "Hi"));
        assert_eq!(c.assignees, ["@a"]);
        assert_eq!(c.tags, ["x"]);
        assert_eq!(c.due.as_deref(), Some("2026-12-20"));
        assert_eq!(c.priority, None);
    }

    #[test]
    fn rejects_bad_cards() {
        let ok = "type: task\nid: TL-1\ntitle: t\ntask_status: todo\ncreated: 2026-12-10\n";
        assert!(card(&format!("---\n{ok}---\n")).is_ok());
        for (bad, why) in [
            (ok.replace("todo", "later"), "unknown status"),
            (ok.replace("type: task", "type: note"), "`type`"),
            (ok.replace("title: t\n", ""), "missing `title`"),
            (format!("{ok}tags: x\n"), "`tags` must be a list"),
            (format!("{ok}id: TL-9\n"), "duplicate"),
        ] {
            let err = card(&format!("---\n{bad}---\n")).unwrap_err();
            assert!(err.contains(why), "{why}: {err}");
        }
    }

    #[test]
    fn id_numbers_sort_naturally() {
        assert!(id_number("TL-2") < id_number("TL-10"));
        assert_eq!(id_number("odd"), u64::MAX);
    }
}

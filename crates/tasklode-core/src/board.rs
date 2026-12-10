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
    pub statuses: Vec<String>,
    pub boards: Vec<BoardDef>,
    /// Frontmatter key holding the column (`fields.status`, default `task_status`).
    pub status_field: String,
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
    pub columns: Vec<String>,
    /// Sorted by column order, then rank, then ID number.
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

    fn parse(text: &str) -> Result<Self, String> {
        let docs = Yaml::load_from_str(text).map_err(|e| e.to_string())?;
        let doc = docs.first().ok_or("empty file")?;
        let statuses = strings(get(doc, "statuses")).ok_or("`statuses` must be a list")?;
        if statuses.is_empty() {
            return Err("`statuses` is empty".into());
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
        Ok(Self {
            statuses,
            boards,
            status_field,
        })
    }

    pub fn load_board(&self, root: &Path, id: &str) -> Option<Board> {
        let def = self.boards.iter().find(|b| b.id == id)?;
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
            let rel = rel.to_string_lossy().replace('\\', "/");
            match fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| self.card(rel.clone(), &text))
            {
                Ok(card) => cards.push(card),
                Err(error) => invalid.push(Invalid { path: rel, error }),
            }
        }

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

        let column = |s: &str| self.statuses.iter().position(|x| x == s);
        cards.sort_by_cached_key(|c| {
            (
                column(&c.status),
                c.rank.is_none(),
                c.rank.clone(),
                id_number(&c.id),
                c.id.clone(),
            )
        });
        Some(Board {
            id: def.id.clone(),
            columns: self.statuses.clone(),
            cards,
            invalid,
        })
    }

    fn card(&self, path: String, text: &str) -> Result<Card, String> {
        let file = TaskFile::parse(text).map_err(|e| e.to_string())?;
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
        if !self.statuses.contains(&status) {
            return Err(format!("unknown status `{status}`"));
        }
        required("created")?;
        let list = |key: &str| match get(doc, key) {
            None => Ok(Vec::new()),
            Some(v) => strings(Some(v)).ok_or(format!("`{key}` must be a list of strings")),
        };
        Ok(Card {
            path,
            id: required("id")?,
            title: required("title")?,
            status,
            assignees: list("assignees")?,
            priority: text_of(doc, "priority"),
            tags: list("tags")?,
            due: text_of(doc, "due"),
            rank: text_of(doc, "rank"),
        })
    }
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
        assert_eq!(c.statuses, ["todo", "done"]);
        assert_eq!(c.boards[0].path, PathBuf::from("b"));
        assert_eq!(c.status_field, "task_status");
        let mapped = format!("{CONFIG}fields:\n  status: state\n");
        assert_eq!(Config::parse(&mapped).unwrap().status_field, "state");
        assert!(Config::parse("boards: []").is_err());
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

//! Reading a repository: `.tasklode/config.yml` and the task files of a board.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use saphyr::{LoadableYamlNode, Scalar, Yaml};
use serde::Serialize;

use crate::links::{LinkGraph, LinkProblem, LinkTask};
use crate::settings::{CONFIG, USERS, checked_path};
use crate::{ParseError, TaskFile, edit::key_colon, fingerprint::version};

/// The parts of `.tasklode/config.yml` the board needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Optional project label shown in the web UI.
    pub name: Option<String>,
    pub boards: Vec<BoardDef>,
    pub default_board: Option<String>,
    pub fields: FieldMapping,
    pub id_prefix: String,
    pub defaults: BoardOptions,
    pub(crate) config_version: String,
    pub(crate) actor: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BoardOptions {
    pub(crate) rules: crate::rules::Rules,
    pub statuses: Vec<Status>,
    pub priorities: Vec<String>,
    pub priority_colors: HashMap<String, String>,
    pub priority_animations: HashMap<String, bool>,
    pub areas: Vec<String>,
    pub done_statuses: Vec<String>,
    pub locked: bool,
    pub agent_queue: AgentQueue,
}

pub(crate) const BOARD_OPTION_KEYS: &[&str] = &[
    "rules",
    "locked",
    "areas",
    "statuses",
    "done_statuses",
    "priorities",
    "next",
    "handoff",
    "respect_blocked_by",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AgentQueue {
    pub columns: Option<Vec<String>>,
    pub status: Option<String>,
    pub respect_blocked_by: bool,
}

impl Default for AgentQueue {
    fn default() -> Self {
        Self {
            columns: None,
            status: None,
            respect_blocked_by: true,
        }
    }
}

impl AgentQueue {
    fn parse(doc: &Yaml) -> Result<Self, String> {
        let setting = |section, key| {
            let Some(mapping) = get(doc, section) else {
                return Ok(None);
            };
            if !mapping.is_mapping() {
                return Err(format!("`{section}` must be a mapping"));
            }
            Ok(get(mapping, key))
        };
        Ok(Self {
            respect_blocked_by: match get(doc, "respect_blocked_by") {
                None => true,
                Some(Yaml::Value(Scalar::Boolean(value))) => *value,
                _ => return Err("`respect_blocked_by` must be true or false".into()),
            },
            columns: setting("next", "columns")?
                .map(|value| {
                    strings(Some(value)).ok_or("`next.columns` must be a list of status IDs")
                })
                .transpose()?,
            status: setting("handoff", "status")?
                .map(|value| scalar(value).ok_or("`handoff.status` must be a status ID"))
                .transpose()?,
        })
    }

    pub(crate) fn validate(&self, statuses: &[Status]) -> Result<(), String> {
        let mut seen = HashSet::new();
        for id in self.columns.iter().flatten() {
            if !statuses.iter().any(|column| column.id == *id) {
                return Err(format!("`next.columns`: unknown status `{id}`"));
            }
            if !seen.insert(id) {
                return Err(format!("`next.columns`: status `{id}` is listed twice"));
            }
        }
        if let Some(id) = &self.status
            && !statuses.iter().any(|column| column.id == *id)
        {
            return Err(format!("`handoff.status`: unknown status `{id}`"));
        }
        Ok(())
    }
}

/// Effective frontmatter keys, shared by every interface.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldMapping {
    pub status: String,
    pub assignees: String,
    pub priority: String,
    pub tags: String,
    pub due: String,
    pub title: String,
    pub created: String,
    pub area: String,
}

impl FieldMapping {
    fn parse(doc: &Yaml) -> Result<Self, String> {
        let fields = get(doc, "fields");
        if fields.is_some_and(|value| value.as_mapping().is_none()) {
            return Err("`fields` must be a mapping".into());
        }
        let mut used = HashSet::from([
            "type",
            "id",
            "rank",
            "updated",
            "updated_by",
            "start",
            "scheduled_moves",
            "status_since",
            "archived",
            "related",
            "blocked_by",
            "next_steps",
        ]);
        let mut key = |field, default| {
            let name = match fields.and_then(|fields| get(fields, field)) {
                None => default,
                Some(value) => value
                    .as_str()
                    .ok_or_else(|| format!("`fields.{field}` must be text"))?,
            };
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                || !Yaml::load_from_str(&format!("{name}: true"))
                    .is_ok_and(|docs| docs.first().is_some_and(|doc| get(doc, name).is_some()))
            {
                return Err(format!("`fields.{field}` must be a simple YAML key"));
            }
            if !used.insert(name) {
                return Err(format!(
                    "`fields.{field}` uses an existing task key `{name}`"
                ));
            }
            Ok(name.to_owned())
        };
        Ok(Self {
            status: key("status", "task_status")?,
            assignees: key("assignees", "assignees")?,
            priority: key("priority", "priority")?,
            tags: key("tags", "tags")?,
            due: key("due", "due")?,
            title: key("title", "title")?,
            created: key("created", "created")?,
            area: key("area", "task_area")?,
        })
    }
}

/// A human or agent from `.tasklode/users.yml`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct User {
    pub id: String,
    pub kind: String,
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gitlab: Option<String>,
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
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub in_progress: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub review: bool,
    /// Archive tasks this many days after they entered the column; off when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_archive_days: Option<u32>,
    /// Keys Tasklode does not know; rewriting the list would drop them.
    #[serde(skip)]
    pub(crate) unsupported: Vec<String>,
}

impl Status {
    pub(crate) fn is_in_progress(&self) -> bool {
        self.in_progress
            || self.id.eq_ignore_ascii_case("in-progress")
            || self.name.eq_ignore_ascii_case("in progress")
    }

    pub(crate) fn is_review(&self) -> bool {
        self.review
            || self.id.eq_ignore_ascii_case("review")
            || self.name.eq_ignore_ascii_case("review")
    }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PriorityAppearance {
    pub color: &'static str,
    pub animate: bool,
}

const PRIORITY_DEFAULTS: [(&str, PriorityAppearance); 4] = [
    (
        "critical",
        PriorityAppearance {
            color: "red",
            animate: true,
        },
    ),
    (
        "high",
        PriorityAppearance {
            color: "yellow",
            animate: true,
        },
    ),
    (
        "medium",
        PriorityAppearance {
            color: "blue",
            animate: false,
        },
    ),
    (
        "low",
        PriorityAppearance {
            color: "gray",
            animate: false,
        },
    ),
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BoardDef {
    pub id: String,
    /// Folder of task files, relative to the repository root.
    pub path: PathBuf,
    /// Validated absolute folder, with symbolic links resolved.
    #[serde(skip)]
    pub resolved_path: PathBuf,
    #[serde(skip)]
    options: Option<BoardOptions>,
    #[serde(skip)]
    override_keys: HashSet<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Board<C = Card> {
    pub id: String,
    pub id_prefix: String,
    pub fields: FieldMapping,
    pub columns: Vec<Status>,
    pub locked: bool,
    pub agent_queue: AgentQueue,
    pub config_version: String,
    pub overrides: Vec<&'static str>,
    pub done_statuses: Vec<String>,
    pub priorities: Vec<String>,
    pub priority_colors: HashMap<String, String>,
    pub priority_animations: HashMap<String, bool>,
    pub priority_defaults: HashMap<&'static str, PriorityAppearance>,
    pub areas: Vec<String>,
    pub users: Vec<User>,
    /// Sorted by column order, then rank, then ID number.
    pub cards: Vec<C>,
    pub archived_count: usize,
    pub invalid: Vec<Invalid>,
    /// Tasks whose status is not a column of this board; they can be moved to one.
    pub stray: Vec<Stray>,
    pub link_tasks: Vec<LinkTask>,
    pub link_problems: Vec<LinkProblem>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    /// Repository-relative path with `/` separators.
    pub path: String,
    pub id: String,
    pub title: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
    pub assignees: Vec<String>,
    pub priority: Option<String>,
    pub tags: Vec<String>,
    pub due: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scheduled_moves: Vec<crate::ScheduledMove>,
    pub rank: Option<String>,
    pub blocked_by: Vec<String>,
    pub blocks: Vec<String>,
    pub next_steps: Vec<String>,
    pub previous_steps: Vec<String>,
    pub ready: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_handoff: bool,
    #[serde(skip)]
    pub created: String,
    pub updated: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_by: Option<String>,
    /// When the task entered its current column; written on every status change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_since: Option<String>,
    /// Content hash of the complete task file.
    pub version: String,
    #[serde(skip)]
    pub archived: bool,
}

/// An active task whose status is not a column of its board.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stray {
    pub id: String,
    pub path: String,
    pub status: String,
}

/// A task file the board cannot use; shown with the reason, read-only.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Invalid {
    pub path: String,
    pub error: String,
}

impl BoardDef {
    pub(crate) fn overrides(&self, key: &str) -> bool {
        self.override_keys.contains(key)
    }
}

impl BoardOptions {
    fn parse(doc: &Yaml, repository: bool) -> Result<Self, String> {
        let statuses = get(doc, "statuses")
            .and_then(Yaml::as_vec)
            .ok_or("`statuses` must be a list")?
            .iter()
            .map(status)
            .collect::<Result<Vec<_>, _>>()?;
        if repository && statuses.is_empty() {
            return Err("`statuses` is empty".into());
        }
        for (i, s) in statuses.iter().enumerate() {
            if statuses[..i].iter().any(|x| x.id == s.id) {
                return Err(format!("status `{}` is listed twice", s.id));
            }
        }
        let mut priorities = Vec::new();
        let mut priority_colors = HashMap::new();
        let mut priority_animations = HashMap::new();
        if let Some(value) = get(doc, "priorities") {
            for entry in value.as_vec().ok_or("`priorities` must be a list")? {
                let id = if let Some(mapping) = entry.as_mapping() {
                    let id = text_of(entry, "id").ok_or("each priority mapping needs `id`")?;
                    if mapping
                        .keys()
                        .any(|key| !matches!(key.as_str(), Some("id" | "color" | "animate")))
                    {
                        return Err(format!(
                            "priority `{id}`: expected only id, color and animate"
                        ));
                    }
                    if let Some(value) = get(entry, "color") {
                        let color = value
                            .as_str()
                            .filter(|color| valid_color(color))
                            .ok_or_else(|| format!("priority `{id}`: unknown color"))?;
                        priority_colors.insert(id.clone(), color.into());
                    }
                    if let Some(value) = get(entry, "animate") {
                        let Yaml::Value(Scalar::Boolean(animate)) = value else {
                            return Err(format!("priority `{id}`: animate must be true or false"));
                        };
                        priority_animations.insert(id.clone(), *animate);
                    }
                    id
                } else {
                    scalar(entry).ok_or("a priority must be text or a mapping")?
                };
                if priorities.contains(&id) {
                    return Err(format!("priority `{id}` is listed twice"));
                }
                priorities.push(id);
            }
        }
        let areas = match get(doc, "areas") {
            None => Vec::new(),
            value => strings(value).ok_or("`areas` must be a list of strings")?,
        };
        let mut unique = HashSet::new();
        if areas.iter().any(|area| {
            area.trim() != area
                || area.is_empty()
                || area.chars().any(char::is_control)
                || !unique.insert(area)
        }) {
            return Err("`areas` must contain distinct, non-empty names without leading or trailing whitespace".into());
        }
        let agent_queue = AgentQueue::parse(doc)?;
        if repository {
            agent_queue.validate(&statuses)?;
        }
        Ok(Self {
            rules: crate::rules::Rules::parse(doc, &statuses)?,
            locked: match get(doc, "locked") {
                None => false,
                Some(Yaml::Value(Scalar::Boolean(value))) => *value,
                _ => return Err("`locked` must be true or false".into()),
            },
            statuses,
            priorities,
            priority_colors,
            priority_animations,
            areas,
            done_statuses: match get(doc, "done_statuses") {
                None => vec!["done".into(), "cancelled".into()],
                value => strings(value).ok_or("`done_statuses` must be a list")?,
            },
            agent_queue,
        })
    }

    pub fn first_status(&self) -> Result<&str, crate::WriteError> {
        self.statuses
            .first()
            .map(|column| column.id.as_str())
            .ok_or_else(|| crate::WriteError::Invalid("the board has no columns".into()))
    }
}

impl Config {
    pub(crate) fn effective<'a>(&'a self, board: &'a BoardDef) -> &'a BoardOptions {
        board.options.as_ref().unwrap_or(&self.defaults)
    }

    pub fn board_options(&self, id: &str) -> Result<&BoardOptions, crate::WriteError> {
        Ok(self.effective(self.board(id)?))
    }

    pub fn with_actor(
        mut self,
        root: &Path,
        actor: Option<&str>,
    ) -> Result<Self, crate::WriteError> {
        if let Some(id) = actor {
            validate_actor(root, id)?;
        }
        self.actor = actor.map(str::to_owned);
        Ok(self)
    }

    pub fn load(root: &Path) -> Result<Self, String> {
        Self::load_with_diagnostic(root).map_err(|e| format!("{}: {}", e.path, e.error))
    }

    pub fn load_with_diagnostic(root: &Path) -> Result<Self, Invalid> {
        checked_path(root, Path::new(CONFIG))
            .map_err(|e| e.to_string())
            .and_then(|path| fs::read_to_string(path).map_err(|e| e.to_string()))
            .and_then(|text| Self::parse(root, &text))
            .map_err(|error| Invalid {
                path: root.join(CONFIG).display().to_string(),
                error,
            })
    }

    pub(crate) fn parse(root: &Path, text: &str) -> Result<Self, String> {
        let docs = Yaml::load_from_str(text).map_err(|e| e.to_string())?;
        let doc = docs.first().ok_or("empty file")?;
        let defaults = BoardOptions::parse(doc, true)?;
        let boards = get(doc, "boards")
            .and_then(Yaml::as_vec)
            .ok_or("`boards` must be a list")?
            .iter()
            .map(|b| match (text_of(b, "id"), text_of(b, "path")) {
                (Some(id), Some(path)) => {
                    let path = crate::portable_path(Path::new(&path))
                        .map_err(|error| format!("board `{id}` path `{path}`: {error}"))?;
                    let path = PathBuf::from(path);
                    let resolved_path = resolve_board_path(root, &id, &path)?;
                    let override_keys: HashSet<_> = BOARD_OPTION_KEYS
                        .iter()
                        .copied()
                        .filter(|key| get(b, key).is_some())
                        .collect();
                    let options = if override_keys.is_empty() {
                        None
                    } else {
                        let merged = Yaml::Mapping(
                            BOARD_OPTION_KEYS
                                .iter()
                                .filter_map(|&key| {
                                    get(b, key)
                                        .or_else(|| get(doc, key))
                                        .map(|value| (crate::edit::yaml_key(key), value.clone()))
                                })
                                .collect(),
                        );
                        let mut options = BoardOptions::parse(&merged, false)
                            .map_err(|error| format!("board `{id}`: {error}"))?;
                        let explicit_queue = AgentQueue::parse(b)?;
                        explicit_queue
                            .validate(&options.statuses)
                            .map_err(|error| format!("board `{id}`: {error}"))?;
                        let has_status =
                            |id: &str| options.statuses.iter().any(|status| status.id == id);
                        if !override_keys.contains("next")
                            && let Some(columns) = &mut options.agent_queue.columns
                        {
                            columns.retain(|id| has_status(id));
                        }
                        if !override_keys.contains("handoff")
                            && options
                                .agent_queue
                                .status
                                .as_deref()
                                .is_some_and(|id| !has_status(id))
                        {
                            options.agent_queue.status = None;
                        }
                        Some(options)
                    };
                    Ok(BoardDef {
                        options,
                        override_keys,
                        id,
                        path,
                        resolved_path,
                    })
                }
                _ => Err("each board needs `id` and `path`".to_string()),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let fields = FieldMapping::parse(doc)?;
        Ok(Self {
            name: get(doc, "name")
                .and_then(Yaml::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned),
            boards,
            default_board: get(doc, "default_board")
                .map(|value| {
                    scalar(value)
                        .filter(|id| !id.is_empty())
                        .ok_or("`default_board` must be a board ID")
                })
                .transpose()?,
            fields,
            id_prefix: text_of(doc, "id_prefix").unwrap_or_else(|| "TL".into()),
            defaults,
            config_version: version(text.as_bytes()),
            actor: None,
        })
    }

    pub fn default_board_id(&self) -> Option<&str> {
        self.default_board
            .as_deref()
            .filter(|id| self.boards.iter().any(|board| board.id == *id))
            .or_else(|| self.boards.first().map(|board| board.id.as_str()))
    }

    pub(crate) fn board_markdown_paths(
        root: &Path,
        def: &BoardDef,
    ) -> (Vec<PathBuf>, Vec<Invalid>) {
        let mut invalid = Vec::new();
        let paths = match fs::read_dir(root.join(&def.path)) {
            Ok(entries) => entries,
            // A new board need not have a directory yet.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Vec::new(), invalid),
            Err(e) => {
                invalid.push(Invalid {
                    path: def.path.display().to_string(),
                    error: e.to_string(),
                });
                return (Vec::new(), invalid);
            }
        };
        let mut paths: Vec<PathBuf> = paths
            .filter_map(|entry| match entry {
                Ok(entry) => {
                    let path = entry.path();
                    if path.extension().is_none_or(|x| x != "md") {
                        return None;
                    }
                    let kind = entry.file_type().ok()?;
                    (kind.is_file()
                        || (kind.is_symlink()
                            && crate::tasks::task_target(root, &path)
                                .is_ok_and(|file| file.is_file())))
                    .then_some(path)
                }
                Err(e) => {
                    invalid.push(Invalid {
                        path: def.path.display().to_string(),
                        error: e.to_string(),
                    });
                    None
                }
            })
            .collect();
        paths.sort();
        (paths, invalid)
    }

    /// Every task file of a board, archived ones included, before duplicate checks.
    pub(crate) fn read_board(&self, root: &Path, def: &BoardDef) -> (Vec<Card>, Vec<Invalid>) {
        self.read_board_with(root, def, |_, _, _| {})
    }

    pub(crate) fn read_board_with(
        &self,
        root: &Path,
        def: &BoardDef,
        mut visit: impl FnMut(&Card, &str, bool),
    ) -> (Vec<Card>, Vec<Invalid>) {
        let (paths, mut invalid) = Self::board_markdown_paths(root, def);
        let options = self.effective(def);
        let mut cards = Vec::new();
        for path in paths {
            let rel = def.path.join(path.file_name().unwrap_or_default());
            let rel = rel
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/");
            match fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|bytes| match str::from_utf8(&bytes) {
                    Ok(text) => self.scan_card(rel.clone(), text),
                    Err(error) => {
                        match self.scan_card(rel.clone(), &String::from_utf8_lossy(&bytes)) {
                            Ok(None) => Ok(None),
                            _ => Err(error.to_string()),
                        }
                    }
                }) {
                Ok(Some((card, file))) => {
                    let known = options
                        .statuses
                        .iter()
                        .any(|status| status.id == card.status);
                    visit(&card, file.body(), known);
                    if known {
                        cards.push(card);
                    } else {
                        invalid.push(Invalid {
                            path: rel,
                            error: format!("unknown status `{}`", card.status),
                        });
                    }
                }
                Ok(None) => {}
                Err(error) => invalid.push(Invalid { path: rel, error }),
            }
        }
        (cards, invalid)
    }

    /// Active tasks whose status is not a column of the board; `read_board` reports them as invalid.
    pub(crate) fn stray_cards(&self, root: &Path, def: &BoardDef) -> Vec<Card> {
        let options = self.effective(def);
        Self::board_markdown_paths(root, def)
            .0
            .into_iter()
            .filter_map(|path| {
                let rel = def
                    .path
                    .join(path.file_name().unwrap_or_default())
                    .to_string_lossy()
                    .replace(std::path::MAIN_SEPARATOR, "/");
                let (card, _) = self
                    .scan_card(rel, &fs::read_to_string(&path).ok()?)
                    .ok()??;
                (!card.archived && !options.statuses.iter().any(|s| s.id == card.status))
                    .then_some(card)
            })
            .collect()
    }

    pub(crate) fn repository_cards<'a>(
        &'a self,
        root: &'a Path,
    ) -> impl Iterator<Item = (&'a str, Card)> {
        self.boards.iter().flat_map(|board| {
            self.read_board(root, board)
                .0
                .into_iter()
                .map(|card| (board.id.as_str(), card))
        })
    }

    pub fn open_task_count(&self, root: &Path, board: &BoardDef) -> usize {
        self.read_board(root, board)
            .0
            .iter()
            .filter(|card| {
                !card.archived && !self.effective(board).done_statuses.contains(&card.status)
            })
            .count()
    }

    pub fn load_board(&self, root: &Path, id: &str) -> Option<Board> {
        self.load_board_with_archive_state(root, id, false)
    }

    pub fn load_board_with_archive_state(
        &self,
        root: &Path,
        id: &str,
        archived: bool,
    ) -> Option<Board> {
        self.load_board_as(root, id, archived, std::convert::identity)
    }

    /// Project sorted cards for a client without building a second serialized board.
    pub fn load_board_as<C>(
        &self,
        root: &Path,
        id: &str,
        archived: bool,
        project: impl FnMut(Card) -> C,
    ) -> Option<Board<C>> {
        let def = self.boards.iter().find(|b| b.id == id)?;
        let options = self.effective(def);
        let mut stray = Vec::new();
        let (mut cards, mut invalid) = self.read_board_with(root, def, |card, _, known| {
            if !card.archived && !known {
                stray.push(Stray {
                    id: card.id.clone(),
                    path: card.path.clone(),
                    status: card.status.clone(),
                });
            }
        });
        let other_cards: Vec<_> = self
            .boards
            .iter()
            .filter(|board| board.resolved_path != def.resolved_path)
            .flat_map(|board| {
                self.read_board(root, board)
                    .0
                    .into_iter()
                    .map(|card| (board.id.as_str(), card))
            })
            .collect();
        let duplicates = duplicate_ids(
            root,
            cards.iter().chain(other_cards.iter().map(|(_, card)| card)),
        );
        cards.retain(|card| {
            if let Some(problem) = duplicate_problem(card, &duplicates) {
                invalid.push(problem);
                false
            } else {
                true
            }
        });
        let graph = LinkGraph::new(
            cards.iter().map(|card| (id, card)).chain(
                other_cards
                    .iter()
                    .filter(|(_, card)| !duplicates.contains(&card.id))
                    .map(|(board, card)| (*board, card)),
            ),
            self,
        );
        let link_problems = graph.problems(&duplicates);
        let link_tasks = graph.tasks();
        let archived_count = cards.iter().filter(|card| card.archived).count();
        let mut cards: Vec<_> = cards
            .iter()
            .filter(|card| card.archived == archived)
            .map(|card| {
                let mut card = card.clone();
                graph.populate(&mut card);
                card
            })
            .collect();
        invalid.sort_by(|a, b| a.path.cmp(&b.path));

        sort_cards(&mut cards, options);
        let (users, users_error) = load_users(root);
        invalid.extend(users_error);
        Some(Board {
            stray,
            id: def.id.clone(),
            id_prefix: self.id_prefix.clone(),
            fields: self.fields.clone(),
            columns: options
                .statuses
                .iter()
                .cloned()
                .map(|mut column| {
                    column.review = column.is_review();
                    column
                })
                .collect(),
            priorities: options.priorities.clone(),
            locked: self.check_unlocked(def).is_err(),
            agent_queue: options.agent_queue.clone(),
            config_version: self.config_version.clone(),
            overrides: BOARD_OPTION_KEYS
                .iter()
                .copied()
                .filter(|key| def.overrides(key))
                .collect(),
            done_statuses: options.done_statuses.clone(),
            priority_colors: options.priority_colors.clone(),
            priority_animations: options.priority_animations.clone(),
            priority_defaults: HashMap::from(PRIORITY_DEFAULTS),
            areas: options.areas.clone(),
            users,
            cards: cards.into_iter().map(project).collect(),
            archived_count,
            invalid,
            link_tasks,
            link_problems,
        })
    }

    /// Check all configured boards, counting each parsed task file once.
    pub fn validate_tasks(&self, root: &Path) -> (usize, Vec<Invalid>, Vec<LinkProblem>) {
        let (users, users_error) = load_users(root);
        let mut problems: Vec<_> = users_error.into_iter().collect();
        let mut paths = HashSet::new();
        let mut cards = Vec::new();
        let mut checks = Vec::new();
        for board in &self.boards {
            let (mut found, invalid) = self.read_board(root, board);
            problems.extend(invalid);
            let options = self.effective(board);
            for card in &found {
                if let Some(error) = card
                    .priority
                    .as_ref()
                    .and_then(|p| options.validate_priority(p).err())
                {
                    problems.push(Invalid {
                        path: card.path.clone(),
                        error: error.to_string(),
                    });
                }
                for (key, value) in card.start.iter().map(|s| ("start", s)).chain(
                    card.scheduled_moves
                        .iter()
                        .map(|m| ("scheduled_moves.at", &m.at)),
                ) {
                    if let Err(error) = crate::schedule::validate_time(key, value) {
                        checks.push(LinkProblem {
                            path: card.path.clone(),
                            error: error.to_string(),
                            warning: true,
                        });
                    }
                }
                if let Some(since) = card.status_since.as_deref().filter(|since| {
                    !since.get(..10).is_some_and(crate::tasks::is_date) || since.len() < 11
                }) {
                    checks.push(LinkProblem {
                        path: card.path.clone(),
                        error: format!(
                            "status_since {since:?} is not a valid date and time; auto-archive skips this task"
                        ),
                        warning: true,
                    });
                }
                if let Some(area) = card
                    .area
                    .as_ref()
                    .filter(|area| !options.areas.contains(area))
                {
                    checks.push(LinkProblem {
                        path: card.path.clone(),
                        error: format!("area {area:?} is not listed in config.yml areas"),
                        warning: true,
                    });
                }
            }
            found.retain(|card| {
                let path = root.join(&card.path);
                paths.insert(fs::canonicalize(&path).unwrap_or(path))
            });
            cards.extend(found.into_iter().map(|card| (board.id.as_str(), card)));
        }
        let duplicates = duplicate_ids(root, cards.iter().map(|(_, card)| card));
        for (_, card) in &cards {
            problems.extend(duplicate_problem(card, &duplicates));
            let errors = card
                .assignees
                .iter()
                .filter_map(|user| validate_assignee(&users, user).err());
            problems.extend(errors.map(|error| Invalid {
                path: card.path.clone(),
                error: error.to_string(),
            }));
        }
        problems.sort_by(|a, b| (&a.path, &a.error).cmp(&(&b.path, &b.error)));
        problems.dedup();
        let graph = LinkGraph::new(
            cards
                .iter()
                .filter(|(_, card)| !duplicates.contains(&card.id))
                .map(|(board, card)| (*board, card)),
            self,
        );
        checks.extend(graph.problems(&duplicates));
        let mut temporary_paths = Vec::new();
        for board in &self.boards {
            let Ok(entries) = fs::read_dir(root.join(&board.path)) else {
                continue;
            };
            temporary_paths.extend(entries.flatten().filter_map(|entry| {
                let name = PathBuf::from(entry.file_name());
                (name.extension().is_some_and(|ext| ext == "tasklode-tmp")
                    && entry.file_type().is_ok_and(|kind| kind.is_file()))
                .then(|| {
                    board
                        .path
                        .join(name)
                        .to_string_lossy()
                        .replace(std::path::MAIN_SEPARATOR, "/")
                })
            }));
        }
        temporary_paths.sort_unstable();
        temporary_paths.dedup();
        checks.extend(temporary_paths.into_iter().map(|path| LinkProblem {
            path,
            error: "Tasklode temporary file remains on disk".into(),
            warning: true,
        }));
        if let Ok(folder) = checked_path(root, Path::new(".tasklode"))
            && let Ok(entries) = fs::read_dir(folder)
        {
            let mut locks: Vec<_> = entries
                .flatten()
                .filter(|entry| {
                    entry.file_name().to_string_lossy().ends_with(".lock")
                        && entry.file_type().is_ok_and(|kind| kind.is_file())
                })
                .map(|entry| format!(".tasklode/{}", entry.file_name().to_string_lossy()))
                .collect();
            locks.sort_unstable();
            checks.extend(locks.into_iter().map(|path| LinkProblem {
                path,
                error: "Tasklode lock file present. Remove it only if no Tasklode process is running.".into(),
                warning: true,
            }));
        }
        (cards.len(), problems, checks)
    }

    /// Look up a changed file by path, using its frontmatter as the ID source.
    pub fn task_id_at(&self, root: &Path, path: &Path) -> Option<String> {
        let parent = root.join(path.parent()?).canonicalize().ok()?;
        if path.extension().is_none_or(|ext| ext != "md") {
            return None;
        }
        let file = crate::tasks::task_target(root, &root.join(path)).ok()?;
        if !file.is_file() {
            return None;
        }
        let text = fs::read_to_string(file).ok()?;
        let card = self.card(path.to_str()?.into(), &text).ok()?;
        self.boards
            .iter()
            .any(|board| {
                board.resolved_path == parent
                    && self.effective(board).validate_status(&card.status).is_ok()
            })
            .then_some(())?;
        let id = card.id;
        let (prefix, number) = id.rsplit_once('-')?;
        ((crate::settings::valid_id_prefix(prefix) || prefix == self.id_prefix)
            && !id.chars().any(char::is_control)
            && !number.is_empty()
            && number.bytes().all(|byte| byte.is_ascii_digit()))
        .then_some(id)
    }

    pub(crate) fn card(&self, path: String, text: &str) -> Result<Card, String> {
        let file = TaskFile::parse(text).map_err(|e| e.to_string())?;
        self.card_from_file(path, &file)
    }

    pub(crate) fn card_from_file(&self, path: String, file: &TaskFile) -> Result<Card, String> {
        let docs = Yaml::load_from_str(file.frontmatter()).map_err(|e| e.to_string())?;
        let doc = docs
            .first()
            .filter(|d| d.is_mapping())
            .ok_or("frontmatter is not a mapping")?;
        if !is_task(doc) {
            return Err("`type` must be `task`".into());
        }
        self.card_from_yaml(path, doc, &file.to_text(), file.body())
    }

    fn scan_card(&self, path: String, text: &str) -> Result<Option<(Card, TaskFile)>, String> {
        let file = match TaskFile::parse(text) {
            Ok(file) => file,
            Err(ParseError::MissingFrontmatter) => return Ok(None),
            Err(error @ ParseError::UnclosedFrontmatter) => {
                let yaml = text.split_once('\n').map_or("", |(_, yaml)| yaml);
                let declared = match Yaml::load_from_str(yaml) {
                    Ok(docs) => docs.first().is_some_and(is_task),
                    Err(_) => declares_task_in_broken_yaml(yaml),
                };
                return if declared {
                    Err(error.to_string())
                } else {
                    Ok(None)
                };
            }
        };
        match Yaml::load_from_str(file.frontmatter()) {
            Ok(docs) => docs
                .first()
                .filter(|doc| is_task(doc))
                .map(|doc| {
                    self.card_from_yaml(path, doc, text, file.body())
                        .map(|card| (card, file))
                })
                .transpose(),
            Err(error) if declares_task_in_broken_yaml(file.frontmatter()) => {
                Err(error.to_string())
            }
            Err(_) => Ok(None),
        }
    }

    fn card_from_yaml(
        &self,
        path: String,
        doc: &Yaml,
        text: &str,
        body: &str,
    ) -> Result<Card, String> {
        let required = |key: &str| text_of(doc, key).ok_or(format!("missing `{key}`"));
        let status = required(&self.fields.status)?;
        let created = required(&self.fields.created)?;
        let list = |key: &str| match get(doc, key) {
            None => Ok(Vec::new()),
            Some(v) => strings(Some(v)).ok_or(format!("`{key}` must be a list of strings")),
        };
        let links = |key| match get(doc, key) {
            None => Ok(Vec::new()),
            Some(value) => value
                .as_vec()
                .and_then(|items| {
                    items
                        .iter()
                        .map(|item| item.as_str().map(str::to_owned))
                        .collect()
                })
                .ok_or(format!("`{key}` must be a list of task IDs")),
        };
        let blocked_by = links("blocked_by")?;
        Ok(Card {
            path,
            id: required("id")?,
            title: required(&self.fields.title)?,
            status,
            area: text_of(doc, &self.fields.area),
            assignees: list(&self.fields.assignees)?,
            priority: text_of(doc, &self.fields.priority),
            tags: list(&self.fields.tags)?,
            due: text_of(doc, &self.fields.due),
            start: get(doc, "start").map(|v| scalar(v).unwrap_or_default()),
            scheduled_moves: crate::schedule::parse_moves(doc)?,
            rank: text_of(doc, "rank"),
            ready: blocked_by.is_empty(),
            blocked_by,
            next_steps: links("next_steps")?,
            blocks: Vec::new(),
            previous_steps: Vec::new(),
            has_handoff: crate::notes::has_handoff(body),
            created,
            updated: text_of(doc, "updated"),
            updated_by: text_of(doc, "updated_by"),
            status_since: text_of(doc, "status_since"),
            version: version(text.as_bytes()),
            archived: text_of(doc, "archived").as_deref() == Some("true"),
        })
    }
}

pub(crate) fn resolve_board_path(root: &Path, id: &str, path: &Path) -> Result<PathBuf, String> {
    let error = |why: &str| format!("board `{id}` path `{}`: {why}", path.display());
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(error("use a repository-relative folder without `..`"));
    }
    let relative: PathBuf = path.components().collect();
    let target = root.join(relative);
    let root = root.canonicalize().map_err(|e| error(&e.to_string()))?;
    // shortcut: validate links at load time, use directory handles if paths must be safe against concurrent symlink swaps.
    for ancestor in target.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(_) => {
                let resolved = ancestor.canonicalize().map_err(|e| error(&e.to_string()))?;
                if !resolved.starts_with(&root) {
                    return Err(error("folder resolves outside the repository"));
                }
                return Ok(resolved.join(target.strip_prefix(ancestor).unwrap()));
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(error(&e.to_string())),
        }
    }
    Err(error("repository folder no longer exists"))
}

fn is_task(doc: &Yaml) -> bool {
    text_of(doc, "type").as_deref() == Some("task")
}

fn declares_task_in_broken_yaml(yaml: &str) -> bool {
    // shortcut: recover standalone top-level type declarations, add YAML error recovery if malformed files use multiline declarations.
    yaml.lines().any(|line| {
        key_colon(line, "type").is_some()
            && Yaml::load_from_str(line).is_ok_and(|docs| docs.first().is_some_and(is_task))
    })
}

pub(crate) fn sort_cards(cards: &mut [Card], options: &BoardOptions) {
    let column = |s: &str| options.statuses.iter().position(|x| x.id == s);
    cards.sort_by_cached_key(|c| {
        (
            column(&c.status),
            c.rank.is_none(),
            c.rank.clone(),
            id_number(&c.id),
            c.id.clone(),
        )
    });
}

pub(crate) fn duplicate_ids<'a>(
    root: &Path,
    cards: impl IntoIterator<Item = &'a Card>,
) -> HashSet<String> {
    let mut first_paths = HashMap::new();
    let mut duplicates = HashSet::new();
    for card in cards {
        let path = Path::new(&card.path);
        let first = *first_paths.entry(card.id.as_str()).or_insert(path);
        if first != path {
            // Two board definitions can refer to the same folder.
            let same_file = fs::canonicalize(root.join(first))
                .ok()
                .zip(fs::canonicalize(root.join(path)).ok())
                .is_some_and(|(a, b)| a == b);
            if !same_file {
                duplicates.insert(card.id.clone());
            }
        }
    }
    duplicates
}

pub(crate) fn duplicate_problem(card: &Card, ids: &HashSet<String>) -> Option<Invalid> {
    ids.contains(card.id.as_str()).then(|| Invalid {
        path: card.path.clone(),
        error: format!(
            "duplicate ID {}; Tasklode repairs duplicates automatically or with `tasklode renumber`",
            card.id
        ),
    })
}

pub(crate) fn validate_assignee(users: &[User], id: &str) -> Result<(), crate::WriteError> {
    if users.iter().any(|u| u.id == id) {
        Ok(())
    } else {
        Err(crate::WriteError::Invalid(format!("unknown user `{id}`")))
    }
}

/// Check the CLI's explicit author against the current registry.
pub fn validate_actor(root: &Path, id: &str) -> Result<(), crate::WriteError> {
    if !id.starts_with('@')
        || id.len() == 1
        || id.contains(|ch: char| ch.is_whitespace() || ch.is_control() || ch == ':')
    {
        return Err(crate::WriteError::Invalid(
            "--as requires an @user ID".into(),
        ));
    }
    let (users, invalid) = load_users(root);
    if let Some(problem) = invalid {
        return Err(crate::WriteError::File(format!(
            "{}: {}",
            problem.path, problem.error
        )));
    }
    match validate_assignee(&users, id) {
        Err(_) if crate::users::valid_id(id).is_ok() => Err(crate::WriteError::Invalid(format!(
            "unknown user `{id}`; run `tasklode user add {id} --kind agent` for an agent or `tasklode user add {id} --kind human` for a person"
        ))),
        result => result,
    }
}

/// `.tasklode/users.yml`; a missing file means no users.
pub fn load_users(root: &Path) -> (Vec<User>, Option<Invalid>) {
    match read_users_file(root) {
        Ok((_, users)) => (users, None),
        Err(error) => (
            Vec::new(),
            Some(Invalid {
                path: USERS.into(),
                error,
            }),
        ),
    }
}

pub(crate) fn read_users_file(root: &Path) -> Result<(Option<String>, Vec<User>), String> {
    let path = checked_path(root, Path::new(USERS)).map_err(|error| error.to_string())?;
    match fs::read_to_string(path) {
        Ok(text) => {
            let users = parse_users(&text)?;
            Ok((Some(text), users))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok((None, Vec::new())),
        Err(error) => Err(error.to_string()),
    }
}

pub(crate) fn parse_users(text: &str) -> Result<Vec<User>, String> {
    let docs = Yaml::load_from_str(text).map_err(|e| e.to_string())?;
    let [doc] = docs.as_slice() else {
        return Err("expected a single users document".into());
    };
    let list = get(doc, "users")
        .and_then(Yaml::as_vec)
        .ok_or("`users` must be a list")?;
    let mut ids = HashSet::new();
    list.iter()
        .map(|user| {
            let id = text_of(user, "id").ok_or("each user needs `id`")?;
            let kind = text_of(user, "kind").ok_or("each user needs `kind`")?;
            if !ids.insert(id.clone()) {
                return Err(format!("user `{id}` is listed twice"));
            }
            let username = |key| {
                get(user, key)
                    .map(|value| {
                        let name = match value {
                            Yaml::Value(Scalar::String(name)) => name.to_string(),
                            Yaml::Value(Scalar::Integer(number)) => number.to_string(),
                            _ => return Err(format!("user `{id}`: `{key}` must be a username")),
                        };
                        crate::users::valid_username(key, &name)
                            .map_err(|error| format!("user `{id}`: {error}"))?;
                        Ok(name)
                    })
                    .transpose()
            };
            Ok(User {
                github: username("github")?,
                gitlab: username("gitlab")?,
                id,
                kind,
                name: text_of(user, "name"),
                email: text_of(user, "email"),
            })
        })
        .collect()
}

const STATUS_KEYS: [&str; 8] = [
    "id",
    "name",
    "color",
    "description",
    "limit",
    "in_progress",
    "review",
    "auto_archive_days",
];

fn status(v: &Yaml) -> Result<Status, String> {
    let (id, name, color, description, limit, auto_archive_days) = if v.is_mapping() {
        let id = text_of(v, "id").ok_or("each status mapping needs `id`")?;
        let positive = |key: &str| match text_of(v, key) {
            None => Ok(None),
            Some(n) => n
                .parse::<u32>()
                .ok()
                .filter(|&n| n > 0)
                .map(Some)
                .ok_or(format!("status `{id}`: `{key}` must be a positive number")),
        };
        let limit = positive("limit")?;
        let auto_archive_days = positive("auto_archive_days")?;
        let (name, color, description) = (
            text_of(v, "name"),
            text_of(v, "color"),
            text_of(v, "description"),
        );
        (id, name, color, description, limit, auto_archive_days)
    } else {
        let id = scalar(v).ok_or("a status must be text or a mapping")?;
        (id, None, None, None, None, None)
    };
    if let Some(c) = color.as_deref().filter(|c| !valid_color(c)) {
        return Err(format!("status `{id}`: unknown color `{c}`"));
    }
    let flag = |key| match get(v, key) {
        None => Ok(false),
        Some(Yaml::Value(Scalar::Boolean(value))) => Ok(*value),
        Some(_) => Err(format!("status `{id}`: `{key}` must be true or false")),
    };
    let in_progress = flag("in_progress")?;
    let review = flag("review")?;
    let unsupported = v
        .as_mapping()
        .map(|mapping| {
            mapping
                .keys()
                .filter_map(|key| key.as_str())
                .filter(|key| !STATUS_KEYS.contains(key))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Ok(Status {
        unsupported,
        name: name.unwrap_or_else(|| id.clone()),
        id,
        color,
        description,
        limit,
        in_progress,
        review,
        auto_archive_days,
    })
}

pub(crate) fn get<'a, 'b>(doc: &'a Yaml<'b>, key: &str) -> Option<&'a Yaml<'b>> {
    doc.as_mapping_get(key).filter(|v| !v.is_null())
}

/// A scalar as text; numbers and dates are kept as written.
fn text_of(doc: &Yaml, key: &str) -> Option<String> {
    scalar(get(doc, key)?)
}

pub(crate) fn scalar(v: &Yaml) -> Option<String> {
    match v {
        Yaml::Value(Scalar::String(s)) => Some(s.to_string()),
        Yaml::Value(Scalar::Integer(n)) => Some(n.to_string()),
        Yaml::Value(Scalar::FloatingPoint(n)) => Some(n.to_string()),
        Yaml::Value(Scalar::Boolean(b)) => Some(b.to_string()),
        Yaml::Representation(raw, ..) => Some(raw.to_string()),
        _ => None,
    }
}

pub(crate) fn strings(v: Option<&Yaml>) -> Option<Vec<String>> {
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
        let config = parse_config(CONFIG).unwrap();
        let card = config.card("x.md".into(), text)?;
        config
            .board_options("main")
            .unwrap()
            .validate_status(&card.status)
            .map_err(|_| format!("unknown status `{}`", card.status))?;
        Ok(card)
    }

    fn parse_config(text: &str) -> Result<Config, String> {
        Config::parse(Path::new("."), text)
    }

    #[test]
    fn parses_config_with_default_status_field() {
        let c = parse_config(CONFIG).unwrap();
        let ids: Vec<_> = c.defaults.statuses.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["todo", "done"]);
        assert_eq!(c.defaults.statuses[0].name, "todo");
        assert_eq!(c.boards[0].path, PathBuf::from("b"));
        assert_eq!(c.fields.status, "task_status");
        let mapped = format!("{CONFIG}fields:\n  status: state\n");
        assert_eq!(parse_config(&mapped).unwrap().fields.status, "state");
        assert!(parse_config("boards: []").is_err());
    }

    #[test]
    fn validates_agent_queue_config() {
        assert_eq!(
            parse_config(CONFIG).unwrap().defaults.agent_queue,
            AgentQueue::default()
        );
        for yaml in [
            "next: null\nhandoff: null",
            "next: {columns: null}\nhandoff: {status: null}",
        ] {
            assert_eq!(
                parse_config(&format!("{CONFIG}{yaml}"))
                    .unwrap()
                    .defaults
                    .agent_queue,
                AgentQueue::default()
            );
        }
        for (yaml, key) in [
            ("next: todo", "next"),
            ("next: {columns: todo}", "next.columns"),
            ("next: {columns: [todo, todo]}", "next.columns"),
            ("next: {columns: [missing]}", "next.columns"),
            ("handoff: [todo]", "handoff"),
            ("handoff: {status: [todo]}", "handoff.status"),
            ("handoff: {status: missing}", "handoff.status"),
        ] {
            let error = parse_config(&format!("{CONFIG}{yaml}")).unwrap_err();
            assert!(error.contains(&format!("`{key}`")), "{error}");
        }
    }

    #[test]
    fn short_priorities_inherit_the_standard_appearance() {
        let config = parse_config(&format!(
            "{CONFIG}priorities: [critical, high, medium, low]"
        ))
        .unwrap();
        let board = config
            .load_board_with_archive_state(Path::new("."), "main", false)
            .unwrap();
        assert_eq!(board.priorities, ["critical", "high", "medium", "low"]);
        assert!(board.priority_colors.is_empty());
        assert!(board.priority_animations.is_empty());
        for (id, color, animate) in [
            ("critical", "red", true),
            ("high", "yellow", true),
            ("medium", "blue", false),
            ("low", "gray", false),
        ] {
            assert_eq!(
                board.priority_defaults[id],
                PriorityAppearance { color, animate }
            );
        }
    }

    #[test]
    fn long_priorities_can_override_each_default_independently() {
        let config = parse_config(&format!(
            "{CONFIG}priorities: [{{id: critical, animate: false}}, {{id: high, color: orange}}, {{id: medium}}, {{id: low, color: \"#aabbcc\", animate: true}}]"
        )).unwrap();
        assert_eq!(
            config.defaults.priorities,
            ["critical", "high", "medium", "low"]
        );
        assert_eq!(
            config.defaults.priority_colors,
            HashMap::from([
                ("high".into(), "orange".into()),
                ("low".into(), "#aabbcc".into()),
            ])
        );
        assert_eq!(
            config.defaults.priority_animations,
            HashMap::from([("critical".into(), false), ("low".into(), true),])
        );
        let invalid = format!("{CONFIG}priorities: [{{id: high, animate: \"false\"}}]");
        assert!(
            parse_config(&invalid)
                .unwrap_err()
                .contains("animate must be true or false")
        );
    }

    #[test]
    fn config_paths_are_relative_to_the_repository() {
        let repo = crate::tempdir::Dir::new();
        let config = |path: &str| {
            Config::parse(
                &repo.0,
                &format!(
                    "statuses: [todo]\nboards: [{{id: project, path: {}}}]",
                    crate::settings::quote(path)
                ),
            )
        };
        let absolute = repo.0.to_str().unwrap();
        for path in [
            absolute,
            "../docs",
            "docs/../notes",
            r"C:notes",
            r"C:\notes",
            r"\notes",
            r"docs\..\notes",
            r"\\server\share\notes",
            "docs/C:notes",
        ] {
            assert!(
                config(path).unwrap_err().contains("board `project`"),
                "{path}"
            );
        }
        fs::create_dir_all(repo.0.join("docs/todo")).unwrap();
        for path in ["docs/todo", r"docs\todo", r"docs\\todo\\", r"docs/\todo"] {
            let config = config(path).unwrap();
            let board = &config.boards[0];
            assert_eq!(board.path.to_str(), Some("docs/todo"));
            assert_eq!(
                board.resolved_path,
                repo.0.join("docs/todo").canonicalize().unwrap()
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn metadata_symlinks_cannot_redirect_reads_or_writes() {
        use std::os::unix::fs::symlink;

        for link_directory in [true, false] {
            let repo = crate::tempdir::Dir::new();
            let outside = crate::tempdir::Dir::new();
            let metadata = repo.0.join(".tasklode");
            let users = "users: [{id: '@river', kind: human}]\n";
            fs::write(outside.0.join("config.yml"), CONFIG).unwrap();
            fs::write(outside.0.join("users.yml"), users).unwrap();
            let empty = crate::board_fingerprint(&repo.0);
            if link_directory {
                symlink(&outside.0, &metadata).unwrap();
            } else {
                fs::create_dir(&metadata).unwrap();
                for file in ["config.yml", "users.yml"] {
                    symlink(outside.0.join(file), metadata.join(file)).unwrap();
                }
            }

            let error = Config::load(&repo.0).unwrap_err();
            assert!(error.contains("symbolic link"), "{error}");
            assert!(Config::board_settings(&repo.0).is_err());
            assert!(Config::set_project_name(&repo.0, "Garden").is_err());
            assert!(Config::set_id_prefix(&repo.0, "NEW").is_err());
            assert!(load_users(&repo.0).1.is_some());
            let patch = crate::UserPatch {
                name: Some(Some("River".into())),
                ..Default::default()
            };
            assert!(crate::update_user(&repo.0, "@river", &patch).is_err());
            if link_directory {
                assert!(crate::Preferences::load(&repo.0, "@river").is_err());
                assert!(crate::tasks::lock_task_ids(&repo.0).is_err());
                assert!(metadata.is_symlink());
            } else {
                assert!(metadata.join("config.yml").is_symlink());
                assert!(metadata.join("users.yml").is_symlink());
            }
            assert_eq!(crate::board_fingerprint(&repo.0), empty);
            assert_eq!(fs::read_dir(&outside.0).unwrap().count(), 2);
            assert_eq!(
                fs::read_to_string(outside.0.join("config.yml")).unwrap(),
                CONFIG
            );
            assert_eq!(
                fs::read_to_string(outside.0.join("users.yml")).unwrap(),
                users
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn board_paths_cannot_follow_links_outside_the_repository() {
        use std::os::unix::fs::symlink;

        let repo = crate::tempdir::Dir::new();
        let outside = crate::tempdir::Dir::new();
        symlink(&outside.0, repo.0.join("external")).unwrap();
        symlink(outside.0.join("missing"), repo.0.join("dangling")).unwrap();
        fs::create_dir(repo.0.join("notes")).unwrap();
        symlink("notes", repo.0.join("alias")).unwrap();
        for path in ["external", "external/new", "dangling/"] {
            assert!(
                resolve_board_path(&repo.0, "main", Path::new(path)).is_err(),
                "{path}"
            );
        }
        let task =
            "---\ntype: task\nid: TL-1\ntitle: Task\ntask_status: todo\ncreated: 2026-12-10\n---\n";
        fs::write(outside.0.join("task.md"), task).unwrap();
        symlink(outside.0.join("task.md"), repo.0.join("notes/task.md")).unwrap();
        let config = Config::parse(&repo.0, &CONFIG.replace("path: b", "path: alias")).unwrap();
        let board = config.load_board(&repo.0, "main").unwrap();
        assert!(board.cards.is_empty() && board.invalid.is_empty());
    }

    #[test]
    fn parses_status_mappings() {
        let c = parse_config(
            "statuses:\n  - todo\n  - id: doing\n    name: In progress\n    color: \"#E5A50A\"\n\
             \x20   description: Being worked on\nboards: []\n",
        )
        .unwrap();
        let s = &c.defaults.statuses[1];
        assert_eq!((s.id.as_str(), s.name.as_str()), ("doing", "In progress"));
        assert_eq!(s.color.as_deref(), Some("#E5A50A"));
        assert_eq!(s.description.as_deref(), Some("Being worked on"));
        for bad in [
            "statuses: [{id: a, color: teal}]\nboards: []",
            "statuses: [a, a]\nboards: []",
            "statuses: [{name: x}]\nboards: []",
        ] {
            assert!(parse_config(bad).is_err(), "{bad}");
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

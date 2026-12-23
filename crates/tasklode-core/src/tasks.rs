//! Reading, creating and editing task files.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::board::{BoardDef, BoardOptions, Config, duplicate_ids, load_users, validate_assignee};
use crate::edit::{Edit, block_list_indent};
use crate::fingerprint::version;
use crate::notes::{NotesRange, notes_range};
use crate::settings::{
    WriteError, present, quote, settings_error, write_changes, write_if_unchanged,
    write_settings_file,
};
use crate::{Card, TaskFile};

fn matches_task_id(id: &str, input: &str) -> bool {
    let short = input.strip_prefix('#').unwrap_or(input);
    if !short.is_empty() && short.bytes().all(|b| b.is_ascii_digit()) {
        id.rsplit_once('-')
            .is_some_and(|(_, number)| number == short)
    } else {
        id.to_lowercase() == input.to_lowercase()
    }
}

fn task_boards<'a>(boards: impl Iterator<Item = &'a str>) -> String {
    let mut boards: Vec<_> = boards.collect();
    boards.sort_unstable();
    boards.dedup();
    format!("board(s) `{}`", boards.join("`, `"))
}

pub(crate) fn duplicate_task_error(id: &str, cards: &[(&str, Card)]) -> WriteError {
    let boards = task_boards(
        cards
            .iter()
            .filter(|(_, card)| card.id == id)
            .map(|(board, _)| *board),
    );
    WriteError::Invalid(format!(
        "duplicate task ID `{id}` on {boards}; run `tasklode renumber`"
    ))
}

/// Fields of a task created from the board.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewTask {
    pub title: String,
    pub status: String,
    pub priority: Option<String>,
    pub area: Option<String>,
    #[serde(default)]
    pub assignees: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub due: Option<String>,
    pub description: Option<String>,
    /// Full Markdown body supplied by local callers. The HTTP input uses description.
    #[serde(skip)]
    pub body: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Created {
    pub id: String,
    pub path: String,
}

#[derive(Debug, Serialize)]
pub struct TaskDetails {
    #[serde(flatten)]
    pub card: Card,
    pub created: String,
    pub body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<NotesRange>,
}

impl TaskDetails {
    fn with_links(mut self, snapshot: Card) -> Self {
        self.card.blocks = snapshot.blocks;
        self.card.previous_steps = snapshot.previous_steps;
        self.card.ready = snapshot.ready;
        self
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewNote {
    pub version: String,
    pub text: String,
    pub author: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskPatch {
    pub version: String,
    #[serde(default, deserialize_with = "present")]
    pub fields: Option<TaskFields>,
    #[serde(default, deserialize_with = "present")]
    pub body: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskFields {
    #[serde(default, deserialize_with = "present")]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub status: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub priority: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub area: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub assignees: Option<Vec<String>>,
    #[serde(default, deserialize_with = "present")]
    pub tags: Option<Vec<String>>,
    #[serde(default, deserialize_with = "present")]
    pub due: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub start: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub scheduled_moves: Option<Vec<crate::ScheduledMove>>,
}

pub enum CardPosition<'a> {
    Before(&'a str),
    Top,
    Bottom,
}

pub(crate) const TITLE_MAX: usize = 200;
const DESCRIPTION_MAX: usize = 20_000;
pub(crate) const ID_LOCK: &str = ".tasklode/task-ids.lock";

/// Keep the handle through publication. Removing the file could split waiters across two locks.
pub(crate) fn lock_task_ids(root: &Path) -> Result<fs::File, WriteError> {
    // Inside .git the lock never shows up as an untracked file; elsewhere it is excluded from board commits.
    let git = root.join(".git");
    let path = if git.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
        git.join("tasklode-task-ids.lock")
    } else {
        crate::settings::checked_path(root, Path::new(ID_LOCK))?
    };
    if path.symlink_metadata().is_ok_and(|meta| !meta.is_file()) {
        return Err(WriteError::Refused(format!(
            "{}: expected a regular lock file",
            path.display()
        )));
    }
    let file = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|error| settings_error(&path, &error))?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) => {
                if start.elapsed() >= Duration::from_secs(1) {
                    return Err(WriteError::Busy(path));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(fs::TryLockError::Error(error)) => return Err(settings_error(&path, &error)),
        }
    }
}

impl Config {
    /// Write a new task file `<ID>-<slug>.md` into the board folder.
    pub fn create_task(
        &self,
        root: &Path,
        board: &str,
        task: &NewTask,
    ) -> Result<Created, WriteError> {
        let def = self.board(board)?;
        self.check_unlocked(def)?;
        let _lock = lock_task_ids(root)?;
        let id = format!("{}-{}", self.id_prefix, self.next_number(root)?);
        let (title, text) = self.render_task(root, self.effective(def), task, &id, None)?;
        self.write_new_task(root, def, id, title, &text)
    }

    pub(crate) fn render_imported_task<'a>(
        &self,
        root: &Path,
        options: &BoardOptions,
        row: &'a crate::import::Row,
        id: &str,
    ) -> Result<(&'a str, String), WriteError> {
        self.render_task(root, options, &row.task, id, Some(row))
    }

    pub(crate) fn create_imported_task(
        &self,
        root: &Path,
        board: &str,
        row: &crate::import::Row,
        highest: &mut u64,
    ) -> Result<(Created, String), WriteError> {
        let board = self.board(board)?;
        *highest = next_after(*highest)?;
        let id = format!("{}-{highest}", self.id_prefix);
        let (title, text) = self.render_imported_task(root, self.effective(board), row, &id)?;
        let created = self.write_new_task(root, board, id, title, &text)?;
        Ok((created, text))
    }

    fn render_task<'a>(
        &self,
        root: &Path,
        options: &BoardOptions,
        task: &'a NewTask,
        id: &str,
        import: Option<&crate::import::Row>,
    ) -> Result<(&'a str, String), WriteError> {
        let title = valid_title(&task.title)?;
        options.validate_status(&task.status)?;
        if let Some(priority) = &task.priority {
            options.validate_priority(priority)?;
        }
        validate_assignees(root, &task.assignees)?;
        let tags = valid_tags(&task.tags)?;
        if let Some(due) = &task.due {
            validate_due(due)?;
        }
        let description = task
            .description
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty());
        if import.is_none()
            && task
                .body
                .as_deref()
                .or(description)
                .is_some_and(|d| d.chars().count() > DESCRIPTION_MAX)
        {
            let field = if task.body.is_some() {
                "body"
            } else {
                "description"
            };
            return Err(WriteError::Invalid(format!("{field} is too long")));
        }

        let mut text = format!(
            "---\ntype: task\nid: {id}\n{}: {}\n{}: {}\n",
            self.fields.title,
            quote(title),
            self.fields.status,
            quote(&task.status)
        );
        if let Some(area) = &task.area {
            options.validate_area(area)?;
            text += &format!("{}: {}\n", self.fields.area, quote(area));
        }
        if !task.assignees.is_empty() {
            let a: Vec<&str> = task.assignees.iter().map(String::as_str).collect();
            text += &format!("{}: {}\n", self.fields.assignees, render_list(&a, None));
        }
        if let Some(p) = &task.priority {
            text += &format!("{}: {}\n", self.fields.priority, quote(p));
        }
        if !tags.is_empty() {
            text += &format!("{}: {}\n", self.fields.tags, render_list(&tags, None));
        }
        if let Some(d) = &task.due {
            text += &format!("{}: {d}\n", self.fields.due);
        }
        if let Some(row) = import
            && !row.blocked_by.is_empty()
        {
            let ids: Vec<_> = row.blocked_by.iter().map(String::as_str).collect();
            text += &format!("blocked_by: {}\n", render_list(&ids, None));
        }
        let created = import
            .and_then(|row| row.created.clone())
            .unwrap_or_else(today);
        text += &format!("{}: {created}\n", self.fields.created);
        if let Some(actor) = &self.actor {
            text += &format!("updated: {}\nupdated_by: {}\n", quote(&now()), quote(actor));
        }
        text += "---\n";
        if let Some(body) = &task.body {
            text.push_str(body);
        } else if let Some(d) = description {
            text += &format!("\n## Description\n\n{d}\n");
        }
        if let Some(row) = import
            && !row.dependencies.is_empty()
        {
            if task.body.as_ref().is_some_and(|body| !body.is_empty()) {
                text.push_str("\n\n");
            }
            text += &format!("Dependencies: {}", row.dependencies.join(", "));
        }
        // The file must read back as a valid card before it is written.
        let file = TaskFile::parse(&text).map_err(|e| WriteError::Invalid(e.to_string()))?;
        self.card_from_file(String::new(), &file)
            .map_err(WriteError::Invalid)?;
        options
            .rules
            .check(root, self.actor.as_deref(), None, &task.status, file.body())?;

        Ok((title, text))
    }

    fn write_new_task(
        &self,
        root: &Path,
        def: &BoardDef,
        id: String,
        title: &str,
        text: &str,
    ) -> Result<Created, WriteError> {
        let rel = def.path.join(format!("{id}-{}.md", slug(title, "task")));
        let path = root.join(&rel);
        let file_err = |e: std::io::Error| WriteError::File(format!("{}: {e}", path.display()));
        fs::create_dir_all(root.join(&def.path)).map_err(file_err)?;
        write_settings_file(&path, None, text)?;
        Ok(Created {
            id,
            path: rel.to_string_lossy().replace('\\', "/"),
        })
    }

    pub fn copy_task(
        &self,
        root: &Path,
        board: &str,
        source: &str,
        status: &str,
    ) -> Result<Created, WriteError> {
        let def = self.board(board)?;
        self.effective(def).validate_status(status)?;
        self.check_unlocked(def)?;
        let _lock = lock_task_ids(root)?;
        let (snapshot, _, text) = self.read_task(root, board, source)?;
        let mut file = TaskFile::parse(&text).map_err(|e| WriteError::Invalid(e.to_string()))?;
        let original = self.details(snapshot.path, &file)?.card;
        if original.id != source || original.archived {
            return Err(WriteError::NotFound(format!("no task `{source}`")));
        }
        self.effective(def)
            .rules
            .check(root, self.actor.as_deref(), None, status, file.body())?;
        let (cards, _) = self.read_board(root, def);
        let titles: std::collections::HashSet<_> = cards
            .iter()
            .filter(|card| !card.archived && card.status == status)
            .map(|card| card.title.as_str())
            .collect();
        let title = (1..)
            .map(|number| {
                let suffix = if number == 1 {
                    " - Copy".to_owned()
                } else {
                    format!(" - Copy ({number})")
                };
                let base: String = original
                    .title
                    .chars()
                    .take(TITLE_MAX - suffix.len())
                    .collect();
                format!("{}{suffix}", base.trim_end())
            })
            .find(|candidate| !titles.contains(candidate.as_str()))
            .expect("a finite set of titles has a free suffix");
        let id = format!("{}-{}", self.id_prefix, self.next_number(root)?);
        for (key, value) in [
            ("id", quote(&id)),
            (self.fields.title.as_str(), quote(&title)),
            (self.fields.status.as_str(), quote(status)),
            (self.fields.created.as_str(), quote(&today())),
            // A copy starts its own stay in the column, so auto-archive does not use the original's.
            ("status_since", quote(&now())),
        ] {
            apply(&mut file, Edit::Set { key, value: &value })?;
        }
        for key in ["rank", "updated", "updated_by"] {
            apply(&mut file, Edit::Remove { key })?;
        }
        if let Some(actor) = self.actor.as_deref() {
            stamp_update(&mut file, &now(), Some(actor))?;
        }
        let new = file.to_text();
        self.card(String::new(), &new)
            .map_err(WriteError::Invalid)?;

        let rel = def.path.join(format!("{id}-{}.md", slug(&title, "task")));
        write_settings_file(&root.join(&rel), None, &new)?;
        Ok(Created {
            id,
            path: rel.to_string_lossy().replace('\\', "/"),
        })
    }

    /// Resolve a CLI ID argument within the selected board and archive state.
    pub fn resolve_task_id(
        &self,
        root: &Path,
        board: &str,
        input: &str,
        archived: bool,
    ) -> Result<String, WriteError> {
        self.resolve_task(root, board, input, archived)
            .map(|card| card.id)
    }

    pub fn resolve_task(
        &self,
        root: &Path,
        board: &str,
        input: &str,
        archived: bool,
    ) -> Result<Card, WriteError> {
        let mut matches = self
            .load_board_with_archive_state(root, board, archived)
            .ok_or_else(|| WriteError::NotFound(format!("no board `{board}`")))?
            .cards
            .into_iter()
            .filter(|card| matches_task_id(&card.id, input));
        match (matches.next(), matches.next()) {
            (Some(card), None) => Ok(card),
            _ => Err(WriteError::NotFound(format!("no task `{input}`"))),
        }
    }

    /// Resolve a CLI task argument and return the board needed for subsequent operations.
    pub fn resolve_task_location<'a>(
        &'a self,
        root: &'a Path,
        board: Option<&str>,
        input: &str,
        archived: bool,
    ) -> Result<(&'a str, Card), WriteError> {
        if let Some(board) = board {
            self.boards
                .iter()
                .find(|def| def.id == board)
                .ok_or_else(|| WriteError::NotFound(format!("no board `{board}`")))?;
        }
        let mut matches: Vec<_> = self
            .repository_cards(root)
            .filter(|(_, card)| matches_task_id(&card.id, input))
            .collect();
        if matches.is_empty() && !archived {
            // A task left in a removed column can still be found, so it can be moved back.
            matches = self
                .boards
                .iter()
                .flat_map(|def| {
                    self.stray_cards(root, def)
                        .into_iter()
                        .map(|card| (def.id.as_str(), card))
                })
                .filter(|(_, card)| matches_task_id(&card.id, input))
                .collect();
        }
        Self::select_task(root, board, input, archived, matches)
    }

    fn select_task<'a>(
        root: &Path,
        board: Option<&str>,
        input: &str,
        archived: bool,
        mut matches: Vec<(&'a str, Card)>,
    ) -> Result<(&'a str, Card), WriteError> {
        let duplicates = duplicate_ids(root, matches.iter().map(|(_, card)| card));
        if let Some(id) = duplicates.iter().min() {
            return Err(duplicate_task_error(id, &matches));
        }
        matches.retain(|(_, card)| card.archived == archived);
        let mut candidates = matches
            .iter()
            .filter(|(found, _)| board.is_none_or(|id| id == *found));
        if let Some((found, card)) = candidates.next() {
            if candidates.all(|(_, other)| other.id == card.id) {
                return Ok((found, card.clone()));
            }
        } else if let Some(board) = board.filter(|_| !matches.is_empty()) {
            let elsewhere = task_boards(matches.iter().map(|(found, _)| *found));
            let found = matches[0].0;
            return Err(WriteError::NotFound(format!(
                "no task `{input}` on board `{board}`; found on {elsewhere}. Select its board explicitly with `--board {found}`."
            )));
        }
        Err(WriteError::NotFound(format!("no task `{input}`")))
    }

    pub fn task_details(
        &self,
        root: &Path,
        board: &str,
        id: &str,
    ) -> Result<TaskDetails, WriteError> {
        self.lookup_details(root, Some(board), id, false)
            .map(|(_, details)| details)
    }

    /// Resolve a CLI argument and read its details from the same repository snapshot.
    pub fn show_task<'a>(
        &'a self,
        root: &Path,
        board: Option<&str>,
        input: &str,
    ) -> Result<(&'a str, TaskDetails), WriteError> {
        self.lookup_details(root, board, input, true)
    }

    fn lookup_details<'a>(
        &'a self,
        root: &Path,
        board: Option<&str>,
        input: &str,
        shorthand: bool,
    ) -> Result<(&'a str, TaskDetails), WriteError> {
        if let Some(id) = board
            && !self.boards.iter().any(|def| def.id == id)
        {
            return Err(WriteError::NotFound(format!("no board `{id}`")));
        }
        let matches = |id: &str| {
            if shorthand {
                matches_task_id(id, input)
            } else {
                id == input
            }
        };
        let mut body = None;
        let mut candidates = Vec::new();
        let mut stray = Vec::new();
        let mut boards = Vec::new();
        for def in &self.boards {
            let (found, _) = self.read_board_with(root, def, |card, text, known| {
                if !matches(&card.id) {
                    return;
                }
                let candidate = (def.id.as_str(), card.clone());
                if known {
                    candidates.push(candidate);
                    if !card.archived && board.is_none_or(|id| id == def.id) {
                        // Only the first match can win. Ambiguous IDs are rejected below.
                        body.get_or_insert_with(|| text.to_owned());
                    }
                } else if !card.archived {
                    stray.push(candidate);
                }
            });
            boards.push((def, found));
        }
        let missing = || WriteError::NotFound(format!("no task `{input}`"));
        let (board, mut card) = if shorthand {
            if candidates.is_empty() {
                let (_, card) = Self::select_task(root, board, input, false, stray)?;
                return Err(WriteError::NotFound(format!("no task `{}`", card.id)));
            }
            Self::select_task(root, board, input, false, candidates)?
        } else {
            candidates
                .into_iter()
                .find(|(id, c)| Some(*id) == board && !c.archived)
                .ok_or_else(missing)?
        };
        let selected = self.board(board)?;
        boards.retain(|(def, _)| def.id == board || def.resolved_path != selected.resolved_path);
        let duplicates = duplicate_ids(root, boards.iter().flat_map(|(_, cards)| cards));
        if duplicates.contains(&card.id) {
            return Err(missing());
        }
        // Only prerequisites and incoming edges can affect this card.
        let blockers: std::collections::HashSet<_> = card.blocked_by.iter().collect();
        let related = boards
            .iter()
            .flat_map(|(def, cards)| cards.iter().map(|c| (def.id.as_str(), c)))
            .filter(|(_, c)| {
                !duplicates.contains(&c.id)
                    && (blockers.contains(&c.id)
                        || c.blocked_by.contains(&card.id)
                        || c.next_steps.contains(&card.id))
            });
        crate::links::LinkGraph::new(related, self).populate(&mut card);
        task_target(root, &root.join(&card.path))?;
        let body = body.ok_or_else(missing)?;
        Ok((
            board,
            TaskDetails {
                created: card.created.clone(),
                card,
                notes: notes_range(&body),
                body,
            },
        ))
    }

    pub fn edit_task(
        &self,
        root: &Path,
        board: &str,
        id: &str,
        patch: &TaskPatch,
    ) -> Result<TaskDetails, WriteError> {
        let options = self.board_options(board)?;
        self.update_task(root, board, id, &patch.version, |file, snapshot| {
            if let Some(fields) = &patch.fields {
                self.edit_task_fields(root, options, file, fields)?;
                if let Some(status) = &fields.status {
                    stamp_status_change(file, &snapshot.status, status)?;
                }
            }
            if let Some(body) = &patch.body
                && body != file.body()
            {
                file.set_body(body);
            }
            Ok(())
        })
    }

    pub fn claim_task(
        &self,
        root: &Path,
        board: &str,
        card: &Card,
    ) -> Result<TaskDetails, WriteError> {
        let actor = self.require_actor("claim")?;
        let options = self.board_options(board)?;
        let status = options.claim_target(card)?;
        let mut assignees: Vec<_> = card.assignees.iter().map(String::as_str).collect();
        if !assignees.contains(&actor) {
            assignees.push(actor);
        }

        self.update_task(root, board, &card.id, &card.version, |file, snapshot| {
            if options.agent_queue.respect_blocked_by && !snapshot.ready {
                return Err(WriteError::Refused(format!(
                    "{} is waiting for unfinished prerequisites",
                    card.id
                )));
            }
            apply(
                file,
                Edit::Set {
                    key: &self.fields.status,
                    value: &quote(&status.id),
                },
            )?;
            stamp_status_change(file, &snapshot.status, &status.id)?;
            apply_list(file, &self.fields.assignees, &assignees)
        })
        .map_err(|error| match error {
            WriteError::Conflict(_) | WriteError::Busy(_) | WriteError::NotFound(_) => {
                WriteError::ClaimConflict(format!(
                    "{} changed or is being written; choose another task",
                    card.id
                ))
            }
            error => error,
        })
    }

    pub fn handoff_task(
        &self,
        root: &Path,
        board: &str,
        card: &Card,
        entries: &[(&str, &str)],
        status: Option<&str>,
    ) -> Result<TaskDetails, WriteError> {
        self.require_actor("handoff")?;
        let options = self.board_options(board)?;
        let status = match status.or(options.agent_queue.status.as_deref()) {
            Some(status) => {
                options.validate_status(status)?;
                status
            }
            None => options
                .statuses
                .get(options.column_index(&card.status)? + 1)
                .map(|column| column.id.as_str())
                .ok_or_else(|| {
                    WriteError::Refused("no next column for handoff; specify --status".into())
                })?,
        };
        self.update_task(root, board, &card.id, &card.version, |file, snapshot| {
            file.replace_handoff(entries)?;
            apply(
                file,
                Edit::Set {
                    key: &self.fields.status,
                    value: &quote(status),
                },
            )?;
            stamp_status_change(file, &snapshot.status, status)
        })
        .map_err(|error| match error {
            WriteError::NotFound(_) => WriteError::Conflict(root.join(&card.path)),
            error => error,
        })
    }

    fn require_actor(&self, command: &str) -> Result<&str, WriteError> {
        self.actor
            .as_deref()
            .ok_or_else(|| WriteError::Invalid(format!("{command} requires --as @member")))
    }

    fn update_task(
        &self,
        root: &Path,
        board: &str,
        id: &str,
        expected: &str,
        edit: impl FnOnce(&mut TaskFile, &Card) -> Result<(), WriteError>,
    ) -> Result<TaskDetails, WriteError> {
        let (snapshot, target, text) = self.read_task(root, board, id)?;
        let path = &snapshot.path;
        if version(text.as_bytes()) != expected {
            return Err(WriteError::Conflict(path.into()));
        }
        let mut file = TaskFile::parse(&text).map_err(|e| WriteError::Invalid(e.to_string()))?;
        let original = self.details(path.clone(), &file)?;
        if original.card.id != id || original.card.archived {
            return Err(WriteError::Conflict(path.into()));
        }
        edit(&mut file, &snapshot)?;
        if file.to_text() == text {
            return Ok(original.with_links(snapshot));
        }

        stamp_update(&mut file, &now(), self.actor.as_deref())?;
        let new = file.to_text();
        let details = self.details(path.clone(), &file)?;
        if details.card.id != id || details.card.archived {
            return Err(WriteError::Invalid(
                "an edit must keep the task ID and archive state".into(),
            ));
        }
        self.board_options(board)?.rules.check(
            root,
            self.actor.as_deref(),
            Some(&original.card.status),
            &details.card.status,
            file.body(),
        )?;
        if details.card.title != original.card.title
            && self
                .read_board(root, self.board(board)?)
                .0
                .iter()
                .any(|card| {
                    !card.archived
                        && card.id != id
                        && card.status == details.card.status
                        && card.title == details.card.title
                })
        {
            return Err(WriteError::Invalid(
                "a task with this title already exists in this column".into(),
            ));
        }
        write_if_unchanged(&target, &text, &new)?;
        Ok(details.with_links(snapshot))
    }

    pub fn add_note(
        &self,
        root: &Path,
        board: &str,
        id: &str,
        note: &NewNote,
    ) -> Result<TaskDetails, WriteError> {
        let (snapshot, target, text) = self.read_task(root, board, id)?;
        let path = &snapshot.path;
        let mut file = TaskFile::parse(&text).map_err(|e| WriteError::Invalid(e.to_string()))?;
        let card = self
            .card_from_file(path.clone(), &file)
            .map_err(WriteError::Invalid)?;
        if version(text.as_bytes()) != note.version || card.id != id || card.archived {
            return Err(WriteError::Conflict(path.into()));
        }
        if note.text.trim().is_empty()
            || note.text.chars().count() > 500
            || note
                .text
                .contains(['\n', '\r', '\u{0085}', '\u{2028}', '\u{2029}', '\0'])
        {
            return Err(WriteError::Invalid(
                "a note must be one line of 1 to 500 characters".into(),
            ));
        }
        let (users, invalid) = load_users(root);
        if let Some(problem) = invalid {
            return Err(WriteError::Invalid(format!(
                "{}: {}",
                problem.path, problem.error
            )));
        }
        if let (Some(actor), Some(author)) = (&self.actor, &note.author)
            && actor != author
        {
            return Err(WriteError::Invalid(
                "--as and --author must name the same user".into(),
            ));
        }
        let author = match self.actor.as_deref().or(note.author.as_deref()) {
            Some(id) => {
                validate_assignee(&users, id)?;
                id
            }
            None => users
                .iter()
                .find(|user| user.kind == "human")
                .map_or("@me", |user| &user.id),
        };
        if !author.starts_with('@')
            || author.len() == 1
            || author.contains(|ch: char| ch.is_whitespace() || ch.is_control() || ch == ':')
        {
            return Err(WriteError::Invalid(
                "a note author must be an @user ID".into(),
            ));
        }

        let timestamp = now();
        file.append_note(&format!("- {} {author}: {}", &timestamp[..10], note.text))?;
        stamp_update(&mut file, &timestamp, self.actor.as_deref())?;
        let new = file.to_text();
        let details = self.details(path.clone(), &file)?;
        write_if_unchanged(&target, &text, &new)?;
        Ok(details.with_links(snapshot))
    }

    // Use the board's duplicate and archive checks before resolving an ID to a path.
    fn read_task(
        &self,
        root: &Path,
        board: &str,
        id: &str,
    ) -> Result<(Card, PathBuf, String), WriteError> {
        let card = self.find_task(root, board, id, false)?;
        let (target, text) = read_task_file(root, &card)?;
        self.check_task_write(root, &target)?;
        if version(text.as_bytes()) != card.version {
            return Err(WriteError::Conflict(root.join(card.path)));
        }
        Ok((card, target, text))
    }

    fn find_task(
        &self,
        root: &Path,
        board: &str,
        id: &str,
        archived: bool,
    ) -> Result<Card, WriteError> {
        self.load_board_with_archive_state(root, board, archived)
            .ok_or_else(|| WriteError::NotFound(format!("no board `{board}`")))?
            .cards
            .into_iter()
            .find(|c| c.id == id)
            .ok_or_else(|| WriteError::NotFound(format!("no task `{id}`")))
    }

    fn details(&self, path: String, file: &TaskFile) -> Result<TaskDetails, WriteError> {
        let card = self
            .card_from_file(path, file)
            .map_err(WriteError::Invalid)?;
        Ok(TaskDetails {
            created: card.created.clone(),
            card,
            body: file.body().into(),
            notes: notes_range(file.body()),
        })
    }

    fn edit_task_fields(
        &self,
        root: &Path,
        options: &BoardOptions,
        file: &mut TaskFile,
        fields: &TaskFields,
    ) -> Result<(), WriteError> {
        if let Some(title) = &fields.title {
            let value = quote(valid_title(title)?);
            apply(
                file,
                Edit::Set {
                    key: &self.fields.title,
                    value: &value,
                },
            )?;
        }
        if let Some(status) = &fields.status {
            options.validate_status(status)?;
            apply(
                file,
                Edit::Set {
                    key: &self.fields.status,
                    value: &quote(status),
                },
            )?;
        }
        for (name, key, field) in [
            ("priority", self.fields.priority.as_str(), &fields.priority),
            ("due", self.fields.due.as_str(), &fields.due),
            ("start", "start", &fields.start),
            ("area", self.fields.area.as_str(), &fields.area),
        ] {
            match field {
                Some(Some(value)) => {
                    match name {
                        "priority" => options.validate_priority(value)?,
                        "area" => options.validate_area(value)?,
                        "start" => crate::schedule::validate_time(name, value)?,
                        _ => validate_due(value)?,
                    }
                    apply(
                        file,
                        Edit::Set {
                            key,
                            value: &quote(value),
                        },
                    )?;
                }
                Some(None) => apply(file, Edit::Remove { key })?,
                None => {}
            }
        }
        if let Some(moves) = &fields.scheduled_moves {
            let key = "scheduled_moves";
            let mut value = String::new();
            for entry in moves {
                crate::schedule::validate_time("scheduled_moves.at", &entry.at)?;
                options.validate_status(&entry.to)?;
                value += &format!(
                    "\n  - at: {}\n    to: {}",
                    quote(&entry.at),
                    quote(&entry.to)
                );
                if let Some(from) = &entry.from {
                    options.validate_status(from)?;
                    value += &format!("\n    from: {}", quote(from));
                }
            }
            apply(
                file,
                if moves.is_empty() {
                    Edit::Remove { key }
                } else {
                    Edit::Set { key, value: &value }
                },
            )?;
        }
        if let Some(assignees) = &fields.assignees {
            validate_assignees(root, assignees)?;
            let users: Vec<&str> = assignees.iter().map(String::as_str).collect();
            apply_list(file, &self.fields.assignees, &users)?;
        }
        if let Some(tags) = &fields.tags {
            apply_list(file, &self.fields.tags, &valid_tags(tags)?)?;
        }
        Ok(())
    }

    pub fn archive_task(&self, root: &Path, board: &str, id: &str) -> Result<(), WriteError> {
        let card = self.find_task(root, board, id, false)?;
        self.change_archive_state(root, &card, false).map(|_| ())
    }

    /// Restore a card to its existing column and return its status.
    pub fn restore_task(&self, root: &Path, board: &str, id: &str) -> Result<String, WriteError> {
        let card = self.find_task(root, board, id, true)?;
        self.change_archive_state(root, &card, false)
    }

    pub(crate) fn change_archive_state(
        &self,
        root: &Path,
        card: &Card,
        exact: bool,
    ) -> Result<String, WriteError> {
        let conflict = || WriteError::Conflict(root.join(&card.path));
        let (target, text) = read_task_file(root, card)?;
        self.check_task_write(root, &target)?;
        let mut file = TaskFile::parse(&text).map_err(|_| conflict())?;
        let current = self
            .card_from_file(card.path.clone(), &file)
            .map_err(|_| conflict())?;
        if current.id != card.id
            || current.status != card.status
            || current.archived != card.archived
            // Automatic changes act only on the file they decided about.
            || (exact && current.version != card.version)
        {
            return Err(conflict());
        }
        let edit = if current.archived {
            Edit::Remove { key: "archived" }
        } else {
            Edit::Set {
                key: "archived",
                value: "true",
            }
        };
        apply(&mut file, edit).map_err(|e| WriteError::Invalid(format!("{}: {e}", card.path)))?;
        let timestamp = now();
        if current.archived {
            // A restored task starts a new stay in its column.
            apply(
                &mut file,
                Edit::Set {
                    key: "status_since",
                    value: &quote(&timestamp),
                },
            )
            .map_err(|e| WriteError::Invalid(format!("{}: {e}", card.path)))?;
        }
        stamp_update(&mut file, &timestamp, self.actor.as_deref())
            .map_err(|e| WriteError::Invalid(format!("{}: {e}", card.path)))?;
        let updated = self
            .card_from_file(card.path.clone(), &file)
            .map_err(WriteError::Invalid)?;
        if updated.id != current.id
            || updated.status != current.status
            || updated.archived == current.archived
        {
            return Err(WriteError::Invalid(
                "changing archive state must keep the task ID and status".into(),
            ));
        }
        write_if_unchanged(&target, &text, &file.to_text())?;
        Ok(updated.status)
    }

    /// Set `archived: true` on every valid task of `status` in `board`; returns how many.
    pub fn archive_column(
        &self,
        root: &Path,
        board: &str,
        status: &str,
    ) -> Result<usize, WriteError> {
        self.check_unlocked(self.board(board)?)?;
        let cards: Vec<Card> = self
            .load_board(root, board)
            .ok_or_else(|| WriteError::NotFound(format!("no board `{board}`")))?
            .cards
            .into_iter()
            .filter(|c| c.status == status)
            .collect();
        for card in &cards {
            self.change_archive_state(root, card, false)?;
        }
        Ok(cards.len())
    }

    /// Move a card and return its previous status. If the target column has
    /// cards without a usable rank, they get evenly spaced ranks first.
    pub fn move_card(
        &self,
        root: &Path,
        board: &str,
        id: &str,
        status: &str,
        position: CardPosition<'_>,
    ) -> Result<String, WriteError> {
        self.check_unlocked(self.board(board)?)?;
        let invalid = |m: String| WriteError::Invalid(m);
        self.board_options(board)?.validate_status(status)?;
        let cards = self
            .load_board(root, board)
            .ok_or_else(|| invalid(format!("no board `{board}`")))?
            .cards;
        let stray;
        let card = match cards.iter().find(|c| c.id == id) {
            Some(card) => card,
            None => {
                stray = self
                    .stray_cards(root, self.board(board)?)
                    .into_iter()
                    .find(|c| c.id == id);
                stray
                    .as_ref()
                    .ok_or_else(|| invalid(format!("no card `{id}`")))?
            }
        };
        let column: Vec<&Card> = cards
            .iter()
            .filter(|c| c.status == status && c.id != id)
            .collect();
        let index = match position {
            CardPosition::Bottom => column.len(),
            CardPosition::Top => 0,
            CardPosition::Before(b) => column
                .iter()
                .position(|c| c.id == b)
                .ok_or_else(|| invalid(format!("no card `{b}` in `{status}`")))?,
        };

        let mut ranks: Vec<String> = column
            .iter()
            .map(|c| c.rank.clone().unwrap_or_default())
            .collect();
        let usable = ranks.iter().all(|r| rank::valid(r)) && ranks.windows(2).all(|w| w[0] < w[1]);
        let timestamp = now();
        let mut changes = Vec::new();
        if !usable {
            ranks = rank::spread(column.len());
            for (c, r) in column.iter().zip(&ranks) {
                changes.push(self.move_change(
                    root,
                    c,
                    None,
                    &[("rank", &quote(r))],
                    self.actor.as_ref().map(|_| timestamp.as_str()),
                )?);
            }
        }
        let prev = index.checked_sub(1).map_or("", |i| ranks[i].as_str());
        let new_rank = rank::between(prev, ranks.get(index).map(String::as_str));
        let mut fields = vec![("rank", quote(&new_rank))];
        if card.status != status {
            fields.push((self.fields.status.as_str(), quote(status)));
            fields.push(("status_since", quote(&timestamp)));
        }
        let fields: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
        changes.push(self.move_change(
            root,
            card,
            Some((board, status)),
            &fields,
            Some(&timestamp),
        )?);
        write_changes(&changes)?;
        Ok(card.status.clone())
    }

    fn move_change(
        &self,
        root: &Path,
        card: &Card,
        destination: Option<(&str, &str)>,
        fields: &[(&str, &str)],
        timestamp: Option<&str>,
    ) -> Result<(PathBuf, String, String), WriteError> {
        let (target, text) = read_task_file(root, card)?;
        self.check_task_write(root, &target)?;
        let conflict = || WriteError::Conflict(target.clone());
        let mut file = TaskFile::parse(&text).map_err(|_| conflict())?;
        let current = self
            .card_from_file(card.path.clone(), &file)
            .map_err(|_| conflict())?;
        if current.id != card.id
            || current.status != card.status
            || current.rank != card.rank
            || current.archived
        {
            return Err(conflict());
        }
        if let Some((board, status)) = destination {
            self.board_options(board)?.rules.check(
                root,
                self.actor.as_deref(),
                Some(&current.status),
                status,
                file.body(),
            )?;
        }
        for (key, value) in fields {
            apply(&mut file, Edit::Set { key, value })
                .map_err(|e| WriteError::File(format!("{}: {e}", card.path)))?;
        }
        if let Some(timestamp) = timestamp {
            stamp_update(&mut file, timestamp, self.actor.as_deref())
                .map_err(|e| WriteError::File(format!("{}: {e}", card.path)))?;
        }
        Ok((target, text, file.to_text()))
    }

    pub(crate) fn board(&self, id: &str) -> Result<&BoardDef, WriteError> {
        self.boards
            .iter()
            .find(|b| b.id == id)
            .ok_or_else(|| WriteError::Invalid(format!("no board `{id}`")))
    }

    fn next_number(&self, root: &Path) -> Result<u64, WriteError> {
        next_after(self.task_numbers(root).0)
    }

    /// Reserve numbers for archived and invalid tasks as well as visible cards.
    pub(crate) fn task_numbers(&self, root: &Path) -> (u64, Vec<(String, String)>) {
        let prefix = format!("{}-", self.id_prefix);
        let file_number = |name: &str| -> Option<u64> {
            let rest = name.strip_prefix(&prefix).or_else(|| {
                let (prefix, rest) = name.split_once('-')?;
                crate::settings::valid_id_prefix(prefix).then_some(rest)
            })?;
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        };
        let mut ids = Vec::new();
        let mut highest = 0;
        for board in &self.boards {
            let (cards, invalid) = self.read_board(root, board);
            ids.extend(cards.into_iter().map(|card| (card.id, card.path)));
            for entry in invalid {
                if let Some(number) = entry.path.rsplit('/').next().and_then(file_number) {
                    highest = highest.max(number);
                }
                if let Ok(text) = fs::read_to_string(root.join(&entry.path))
                    && let Ok(file) = TaskFile::parse(&text)
                    && let Ok(yaml) = crate::edit::read_mapping(file.frontmatter())
                    && let Some(id) = yaml
                        .get(&crate::edit::yaml_key("id"))
                        .and_then(crate::board::scalar)
                {
                    ids.push((id, entry.path));
                }
            }
        }
        for (id, _) in &ids {
            if let Some(number) = task_number(id) {
                highest = highest.max(number);
            }
        }
        (highest, ids)
    }
}

impl BoardOptions {
    /// Check the snapshot before selection. The write still checks the file version.
    pub fn claim_target(&self, card: &Card) -> Result<&crate::Status, WriteError> {
        let current = self.column_index(&card.status)?;
        if self.done_statuses.contains(&card.status) {
            return Err(WriteError::Refused(format!(
                "{} is in a done column",
                card.id
            )));
        }
        let second = self
            .statuses
            .get(1)
            .filter(|column| !self.done_statuses.contains(&column.id));
        let in_progress = |column: &&crate::Status| {
            column.is_in_progress() && !self.done_statuses.contains(&column.id)
        };
        let forward = self.statuses[current + 1..].iter().find(in_progress);
        if !card.assignees.is_empty()
            && (self.statuses[current].is_in_progress()
                || forward.is_none() && second.is_some_and(|column| column.id == card.status))
        {
            return Err(WriteError::ClaimConflict(format!(
                "{} is already assigned in an in-progress column; choose another task",
                card.id
            )));
        }
        forward
            .or(second)
            .ok_or_else(|| WriteError::Refused("no in-progress column is available".into()))
    }

    fn column_index(&self, status: &str) -> Result<usize, WriteError> {
        self.statuses
            .iter()
            .position(|column| column.id == status)
            .ok_or_else(|| WriteError::Invalid(format!("no status `{status}`")))
    }

    pub(crate) fn validate_area(&self, area: &str) -> Result<(), WriteError> {
        if self.areas.iter().any(|name| name == area) {
            Ok(())
        } else {
            Err(WriteError::Invalid(format!("unknown task area `{area}`")))
        }
    }

    pub(crate) fn validate_status(&self, status: &str) -> Result<(), WriteError> {
        if self.statuses.iter().any(|s| s.id == status) {
            Ok(())
        } else {
            Err(WriteError::Invalid(format!("no status `{status}`")))
        }
    }

    pub(crate) fn validate_priority(&self, priority: &str) -> Result<(), WriteError> {
        // An empty list in config.yml means any priority is allowed.
        if self.priorities.is_empty() || self.priorities.iter().any(|p| p == priority) {
            Ok(())
        } else {
            Err(WriteError::Invalid(format!(
                "unknown priority `{priority}`"
            )))
        }
    }
}

pub(crate) fn task_number(id: &str) -> Option<u64> {
    id.rsplit_once('-')?.1.parse().ok()
}

pub(crate) fn next_after(number: u64) -> Result<u64, WriteError> {
    number.checked_add(1).ok_or_else(|| {
        WriteError::Refused("task number is too large to allocate another ID".into())
    })
}

/// Record when a task entered its column; auto-archive counts from this time.
fn stamp_status_change(file: &mut TaskFile, from: &str, to: &str) -> Result<(), WriteError> {
    if from == to {
        return Ok(());
    }
    apply(
        file,
        Edit::Set {
            key: "status_since",
            value: &quote(&now()),
        },
    )
}

pub(crate) fn stamp_update(
    file: &mut TaskFile,
    timestamp: &str,
    actor: Option<&str>,
) -> Result<(), WriteError> {
    apply(
        file,
        Edit::Set {
            key: "updated",
            value: &quote(timestamp),
        },
    )?;
    if let Some(actor) = actor {
        apply(
            file,
            Edit::Set {
                key: "updated_by",
                value: &quote(actor),
            },
        )?;
    }
    Ok(())
}

fn apply(file: &mut TaskFile, edit: Edit<'_>) -> Result<(), WriteError> {
    file.apply(edit)
        .map_err(|e| WriteError::Invalid(e.to_string()))
}

pub(crate) fn apply_list(file: &mut TaskFile, key: &str, items: &[&str]) -> Result<(), WriteError> {
    let value = render_list(items, block_list_indent(file.frontmatter(), key));
    apply(file, Edit::Set { key, value: &value })
}

fn render_list(items: &[&str], block_indent: Option<usize>) -> String {
    if let Some(indent) = block_indent
        && !items.is_empty()
    {
        let padding = " ".repeat(indent);
        return items
            .iter()
            .map(|item| format!("\n{padding}- {}", quote(item)))
            .collect();
    }
    let quoted: Vec<_> = items.iter().map(|item| quote(item)).collect();
    format!("[{}]", quoted.join(", "))
}

// Keep the board path for display, but read and atomically replace the same file.
pub(crate) fn task_target(root: &Path, path: &Path) -> Result<PathBuf, WriteError> {
    let target = path
        .canonicalize()
        .map_err(|error| task_file_error(path, error))?;
    let root = root
        .canonicalize()
        .map_err(|error| settings_error(root, &error))?;
    if !target.starts_with(root) {
        return Err(WriteError::Invalid(
            "task file resolves outside the repository".into(),
        ));
    }
    Ok(target)
}

fn task_file_error(path: &Path, error: std::io::Error) -> WriteError {
    if error.kind() == std::io::ErrorKind::NotFound {
        WriteError::Conflict(path.into())
    } else {
        settings_error(path, &error)
    }
}

pub(crate) fn read_task_file(root: &Path, card: &Card) -> Result<(PathBuf, String), WriteError> {
    let target = task_target(root, &root.join(&card.path))?;
    let text = fs::read_to_string(&target).map_err(|error| task_file_error(&target, error))?;
    Ok((target, text))
}

fn valid_title(title: &str) -> Result<&str, WriteError> {
    let trimmed = title.trim();
    if trimmed.is_empty() || trimmed.chars().count() > TITLE_MAX || title.contains(['\n', '\r']) {
        return Err(WriteError::Invalid(
            "title must be one line of 1 to 200 characters".into(),
        ));
    }
    Ok(trimmed)
}

fn validate_assignees(root: &Path, assignees: &[String]) -> Result<(), WriteError> {
    if assignees.is_empty() {
        return Ok(());
    }
    let (users, _) = load_users(root);
    for assignee in assignees {
        validate_assignee(&users, assignee)?;
    }
    Ok(())
}

fn valid_tags(tags: &[String]) -> Result<Vec<&str>, WriteError> {
    if tags.iter().any(|tag| tag.contains(['\n', '\r'])) {
        return Err(WriteError::Invalid("tags must be one line each".into()));
    }
    Ok(tags
        .iter()
        .map(|tag| tag.trim())
        .filter(|tag| !tag.is_empty())
        .collect())
}

/// Compute a tag patch from a task snapshot, applying removals before additions.
pub fn tag_changes(
    current: &[String],
    add: &[String],
    remove: &[String],
) -> Result<Option<Vec<String>>, WriteError> {
    if add.is_empty() && remove.is_empty() {
        return Ok(None);
    }
    let remove = valid_tags(remove)?;
    let mut tags = current.to_vec();
    tags.retain(|tag| !remove.contains(&tag.as_str()));
    for tag in valid_tags(add)? {
        if !tags.iter().any(|t| t == tag) {
            tags.push(tag.into());
        }
    }
    Ok((tags != current).then_some(tags))
}

pub(crate) fn validate_due(due: &str) -> Result<(), WriteError> {
    if is_date(due) {
        Ok(())
    } else {
        Err(WriteError::Invalid(
            "due must be a date like 2026-12-31".into(),
        ))
    }
}

/// Order of cards inside a column: base-36 strings compared as text.
mod rank {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";

    fn digit(c: u8) -> Option<usize> {
        DIGITS.iter().position(|&d| d == c)
    }

    /// Only ranks this module can place a card between.
    pub fn valid(r: &str) -> bool {
        !r.is_empty() && !r.ends_with('0') && r.bytes().all(|c| digit(c).is_some())
    }

    /// A rank strictly between `a` ("" = start) and `b` (None = end).
    pub fn between(a: &str, b: Option<&str>) -> String {
        let (a, mut b) = (a.as_bytes(), b.map(str::as_bytes));
        let mut out = Vec::new();
        for i in 0.. {
            let lo = a.get(i).and_then(|&c| digit(c)).unwrap_or(0);
            let hi = b.map_or(DIGITS.len(), |b| {
                b.get(i).and_then(|&c| digit(c)).unwrap_or(0)
            });
            if hi > lo + 1 {
                out.push(DIGITS[(lo + hi) / 2]);
                break;
            }
            out.push(DIGITS[lo]);
            if hi == lo + 1 {
                b = None; // already below `b`; only `a` constrains the rest
            }
        }
        String::from_utf8(out).expect("ASCII digits")
    }

    /// `n` evenly spaced ranks of equal length.
    pub fn spread(n: usize) -> Vec<String> {
        let space = 36u64.pow(6);
        let step = space / (n as u64 + 1);
        (1..=n as u64)
            .map(|i| {
                let mut v = i * step;
                let mut s = vec![b'0'; 6];
                for d in s.iter_mut().rev() {
                    *d = DIGITS[(v % 36) as usize];
                    v /= 36;
                }
                let s = String::from_utf8(s).expect("ASCII digits");
                // A trailing 0 would leave no room before the next rank's tail.
                if s.ends_with('0') { format!("{s}i") } else { s }
            })
            .collect()
    }
}

pub(crate) fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    let valid_format = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if !valid_format {
        return false;
    }
    let year: u16 = s[..4].parse().unwrap();
    let month: u8 = s[5..7].parse().unwrap();
    let day: u8 = s[8..].parse().unwrap();
    let days = match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    year > 0 && (1..=days).contains(&day)
}

/// File-name part from a title: lowercase ASCII letters and digits joined by `-`.
pub(crate) fn slug(title: &str, fallback: &str) -> String {
    let mut out = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'ą' => 'a',
            'ć' => 'c',
            'ę' => 'e',
            'ł' => 'l',
            'ń' => 'n',
            'ó' => 'o',
            'ś' => 's',
            'ź' | 'ż' => 'z',
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ô' | 'ö' | 'õ' | 'ò' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' | 'č' => 'c',
            'ñ' => 'n',
            'š' => 's',
            'ž' => 'z',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 50 {
            break;
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        fallback.into()
    } else {
        out.into()
    }
}

/// The current time in UTC as an ISO datetime.
pub(crate) fn now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let t = secs % 86_400;
    format!(
        "{}T{:02}:{:02}:{:02}Z",
        civil_date(secs / 86_400),
        t / 3600,
        t / 60 % 60,
        t % 60
    )
}

/// Today's date in UTC as YYYY-MM-DD.
// shortcut: UTC, not the local date; switch to the local zone if users near midnight notice.
pub(crate) fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    civil_date(secs / 86_400)
}

/// Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm).
fn civil_date(days: u64) -> String {
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn details_match_board_links_across_boards_and_archive() {
        let repo = crate::tempdir::Dir::new();
        let root = &repo.0;
        Config::init(root, "board", "TL").unwrap();
        fs::create_dir(root.join("other")).unwrap();
        fs::write(root.join(".tasklode/config.yml"), "statuses: [todo, done]\ndone_statuses: [done]\nboards: [{ id: main, path: board }, { id: other, path: other }]\n").unwrap();
        let write = |folder: &str, id: &str, extra: &str| {
            fs::write(root.join(folder).join(format!("{id}.md")), format!("---\ntype: task\nid: {id}\ntitle: Sample\ncreated: 2026-01-01\n{extra}\n---\n{id} body")).unwrap();
        };
        write("board", "TL-1", "task_status: todo\nblocked_by: [TL-2]");
        write("other", "TL-2", "task_status: done\narchived: true");
        write(
            "other",
            "TL-3",
            "task_status: todo\nblocked_by: [TL-1]\nnext_steps: [TL-1]",
        );
        let config = Config::load(root).unwrap();
        let details = config.task_details(root, "main", "TL-1").unwrap();
        assert_eq!(
            details.card,
            config.load_board(root, "main").unwrap().cards[0]
        );
        assert!(details.card.ready);
        assert_eq!(details.card.blocks, ["TL-3"]);
        assert_eq!(details.card.previous_steps, ["TL-3"]);
        assert_eq!(details.body, "TL-1 body");
        assert_eq!(
            config.show_task(root, None, "#1").unwrap().1.card,
            details.card
        );
        write("board", "TL-2", "task_status: done");
        assert!(
            !config
                .task_details(root, "main", "TL-1")
                .unwrap()
                .card
                .ready
        );
        write("other", "TL-1", "task_status: done\narchived: true");
        assert!(config.task_details(root, "main", "TL-1").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn auto_archive_rechecks_the_target_after_scanning() {
        let repo = crate::tempdir::Dir::new();
        let outside = crate::tempdir::Dir::new();
        Config::init(&repo.0, "board", "TL").unwrap();
        let config = Config::load(&repo.0).unwrap();
        let alias = repo.0.join("board/TL-1.md");
        let target = outside.0.join("TL-1.md");
        let text = "---\ntype: task\nid: TL-1\ntitle: Seeds\ntask_status: done\ncreated: 2026-01-01\n---\n";
        fs::write(&alias, text).unwrap();
        let card = config.find_task(&repo.0, "main", "TL-1", false).unwrap();
        fs::rename(&alias, &target).unwrap();
        std::os::unix::fs::symlink(&target, &alias).unwrap();

        assert!(matches!(
            config.change_archive_state(&repo.0, &card, true),
            Err(WriteError::Invalid(_))
        ));
        assert!(alias.is_symlink());
        assert_eq!(fs::read_to_string(target).unwrap(), text);
    }

    #[cfg(unix)]
    #[test]
    fn task_writes_preserve_symlinks_and_update_their_targets() {
        let repo = crate::tempdir::Dir::new();
        let root = &repo.0;
        Config::init(root, "board", "TL").unwrap();
        let config = Config::load(root).unwrap();
        for (id, status) in [("TL-1", "todo"), ("TL-2", "done")] {
            let target = root.join(format!("{id}.md"));
            fs::write(&target, format!(
                "---\ntype: task\nid: {id}\ncustom: [one, two] # keep\ntitle: {id}\ntask_status: {status}\ncreated: 2026-01-01\n---\n\nOriginal body  \n"
            )).unwrap();
            std::os::unix::fs::symlink(target, root.join(format!("board/{id}.md"))).unwrap();
        }
        let read_target = |id: &str| {
            let alias = root.join(format!("board/{id}.md"));
            assert!(alias.is_symlink());
            let text = fs::read_to_string(root.join(format!("{id}.md"))).unwrap();
            assert!(text.contains("custom: [one, two] # keep\n"));
            assert!(text.contains("\n\nOriginal body  \n"));
            text
        };
        let note = NewNote {
            version: config
                .task_details(root, "main", "TL-1")
                .unwrap()
                .card
                .version,
            text: "Check the seeds".into(),
            author: None,
        };
        let details = config.add_note(root, "main", "TL-1", &note).unwrap();
        assert_eq!(details.card.path, "board/TL-1.md");
        assert!(read_target("TL-1").contains("Check the seeds"));

        config.archive_task(root, "main", "TL-1").unwrap();
        assert!(read_target("TL-1").contains("\narchived: true\n"));
        config.restore_task(root, "main", "TL-1").unwrap();
        let restored = read_target("TL-1");
        assert!(!restored.contains("\narchived:"));
        assert!(restored.contains("\nstatus_since:"));

        config
            .move_card(root, "main", "TL-1", "done", CardPosition::Top)
            .unwrap();
        let moved = read_target("TL-1");
        assert_eq!(
            config.card(details.card.path, &moved).unwrap().status,
            "done"
        );
        assert!(moved.contains("Check the seeds"));
        assert!(read_target("TL-2").contains("\nrank:"));
    }

    #[test]
    fn ranks_fall_between_their_neighbours() {
        let spread = rank::spread(3);
        assert!(spread.windows(2).all(|w| w[0] < w[1]) && spread.iter().all(|r| rank::valid(r)));
        let cases = [
            ("", None),
            ("", Some("1")),
            ("9z", Some("a")),
            ("a", Some("a1")),
            ("zz", None),
            ("az", Some("b")),
        ];
        for (a, b) in cases {
            let r = rank::between(a, b);
            assert!(
                r.as_str() > a && b.is_none_or(|b| r.as_str() < b) && rank::valid(&r),
                "{a} {b:?} -> {r}"
            );
        }
        // Repeated inserts at the same spot keep working.
        let (mut lo, hi) = (String::from("a"), String::from("b"));
        for _ in 0..200 {
            let r = rank::between(&lo, Some(&hi));
            assert!(r > lo && r < hi && rank::valid(&r));
            lo = r;
        }
    }

    #[test]
    fn slugs_and_dates() {
        assert_eq!(
            slug("Zażółć gęślą jaźń: v2!", "task"),
            "zazolc-gesla-jazn-v2"
        );
        assert_eq!(slug("???", "task"), "task");
        assert_eq!(civil_date(0), "1970-01-01");
        assert_eq!(civil_date(20_797), "2026-12-10");
        assert_eq!(civil_date(11_016), "2000-02-29");
        assert!(is_date("2026-12-31") && !is_date("2026-13-01") && !is_date("26-12-31"));
        assert!(is_date("2000-02-29") && !is_date("1900-02-29") && !is_date("2026-04-31"));
    }

    #[test]
    fn hashes_full_file_text_with_fnv1a() {
        assert_eq!(version(b"hello"), "a430d84680aabd0b");
        assert_ne!(version(b"hello\n"), version(b"hello\r\n"));
    }
}

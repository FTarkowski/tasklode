//! Task links are stored on their owning card and resolved across the repository.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    Card, Config, TaskFile, WriteError,
    board::duplicate_ids,
    fingerprint::version,
    settings::{settings_error, write_changes},
    tasks::{apply_list, duplicate_task_error, now, stamp_update},
};

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    BlockedBy,
    NextSteps,
}

impl LinkKind {
    fn key(self) -> &'static str {
        match self {
            Self::BlockedBy => "blocked_by",
            Self::NextSteps => "next_steps",
        }
    }

    fn list(self, card: &Card) -> &[String] {
        match self {
            Self::BlockedBy => &card.blocked_by,
            Self::NextSteps => &card.next_steps,
        }
    }

    fn direction<'a>(self, owner: &'a str, target: &'a str) -> (&'a str, &'a str) {
        match self {
            Self::BlockedBy => (target, owner),
            Self::NextSteps => (owner, target),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkChange {
    pub kind: LinkKind,
    pub ids: Vec<String>,
    pub remove: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LinkProblem {
    pub path: String,
    pub error: String,
    pub warning: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LinkTask {
    pub id: String,
    pub board: String,
    pub title: String,
    pub version: String,
    pub archived: bool,
}

pub(crate) struct LinkGraph<'a> {
    cards: BTreeMap<&'a str, (&'a str, &'a Card)>,
    config: &'a Config,
    blocks: HashMap<&'a str, Vec<&'a str>>,
    previous: HashMap<&'a str, Vec<&'a str>>,
}

impl<'a> LinkGraph<'a> {
    pub(crate) fn new(
        cards: impl IntoIterator<Item = (&'a str, &'a Card)>,
        config: &'a Config,
    ) -> Self {
        let cards: BTreeMap<_, _> = cards
            .into_iter()
            .map(|(board, card)| (card.id.as_str(), (board, card)))
            .collect();
        let mut graph = Self {
            cards,
            config,
            blocks: HashMap::new(),
            previous: HashMap::new(),
        };
        for (&id, (_, card)) in &graph.cards {
            for (links, reverse) in [
                (&card.blocked_by, &mut graph.blocks),
                (&card.next_steps, &mut graph.previous),
            ] {
                let mut seen = HashSet::new();
                for target in links.iter().filter(|target| seen.insert(target.as_str())) {
                    reverse.entry(target.as_str()).or_default().push(id);
                }
            }
        }
        graph
    }

    fn ready(&self, card: &Card) -> bool {
        card.blocked_by.iter().all(|id| {
            self.cards.get(id.as_str()).is_some_and(|(board, blocker)| {
                self.config
                    .board_options(board)
                    .is_ok_and(|settings| settings.done_statuses.contains(&blocker.status))
            })
        })
    }

    pub(crate) fn populate(&self, card: &mut Card) {
        let reverse = |index: &HashMap<&str, Vec<&str>>| {
            index
                .get(card.id.as_str())
                .into_iter()
                .flatten()
                .map(|id| (*id).into())
                .collect()
        };
        card.blocks = reverse(&self.blocks);
        card.previous_steps = reverse(&self.previous);
        card.ready = self.ready(card);
    }

    pub(crate) fn tasks(&self) -> Vec<LinkTask> {
        self.cards
            .values()
            .map(|(board, card)| LinkTask {
                id: card.id.clone(),
                board: (*board).into(),
                title: card.title.clone(),
                version: card.version.clone(),
                archived: card.archived,
            })
            .collect()
    }

    fn successors(&self, id: &str) -> impl Iterator<Item = &'a str> {
        self.blocks
            .get(id)
            .into_iter()
            .flatten()
            .copied()
            .chain(
                self.cards
                    .get(id)
                    .into_iter()
                    .flat_map(|(_, card)| card.next_steps.iter().map(String::as_str)),
            )
            .filter(|id| self.cards.contains_key(id))
    }

    pub(crate) fn problems(&self, duplicates: &HashSet<String>) -> Vec<LinkProblem> {
        let mut problems = Vec::new();
        for (board, card) in self.cards.values() {
            let started = self.config.board_options(board).is_ok_and(|options| {
                options.done_statuses.contains(&card.status)
                    || options
                        .statuses
                        .iter()
                        .any(|status| status.id == card.status && status.is_in_progress())
            });
            let path = &card.path;
            for kind in [LinkKind::BlockedBy, LinkKind::NextSteps] {
                let mut seen = HashSet::new();
                for id in kind.list(card).iter().filter(|id| seen.insert(id.as_str())) {
                    if !self.cards.contains_key(id.as_str()) && !duplicates.contains(id) {
                        problems.push(LinkProblem {
                            path: path.clone(),
                            error: format!("`{}`: unknown task ID `{id}`", kind.key()),
                            warning: false,
                        });
                    }
                }
            }
            if started && !self.ready(card) {
                problems.push(LinkProblem {
                    path: path.clone(),
                    error: format!(
                        "{} is in `{}` with unfinished blockers",
                        card.id, card.status
                    ),
                    warning: true,
                });
            }
        }

        // Iterative depth-first traversal so long chains do not use the call stack.
        let mut visited = HashSet::new();
        let mut in_path = HashSet::new();
        let mut reported = HashSet::new();
        let mut visit = Vec::new();
        for &root in self.cards.keys() {
            visit.push((root, false));
            while let Some((id, exit)) = visit.pop() {
                if exit {
                    in_path.remove(id);
                } else if in_path.contains(id) {
                    if reported.insert(id) {
                        problems.push(LinkProblem {
                            path: self.cards[id].1.path.clone(),
                            error: format!("task link cycle involving `{id}`"),
                            warning: false,
                        });
                    }
                } else if visited.insert(id) {
                    in_path.insert(id);
                    visit.push((id, true));
                    visit.extend(self.successors(id).map(|child| (child, false)));
                }
            }
        }
        problems
    }

    fn check_edge(&self, kind: LinkKind, owner: &str, target: &str) -> Result<(), WriteError> {
        let (from, to) = kind.direction(owner, target);
        let mut visit = vec![to];
        let mut seen = HashSet::new();
        while let Some(id) = visit.pop() {
            if id == from {
                return Err(WriteError::Invalid(format!(
                    "link between `{owner}` and `{target}` would create a cycle"
                )));
            }
            if seen.insert(id) {
                visit.extend(self.successors(id));
            }
        }
        Ok(())
    }

    fn task(&self, id: &str) -> Result<(&'a str, &'a Card), WriteError> {
        self.cards
            .get(id)
            .copied()
            .ok_or_else(|| WriteError::NotFound(format!("no task `{id}`")))
    }
}

impl Config {
    pub fn change_links(
        &self,
        root: &Path,
        board: &str,
        id: &str,
        expected: Option<&str>,
        change: &LinkChange,
    ) -> Result<(), WriteError> {
        let cards = self.link_cards(root, board)?;
        let graph = self.link_graph(
            root,
            &cards,
            std::iter::once(id).chain(change.ids.iter().map(String::as_str)),
        )?;
        let (owner_board, card) = graph.task(id)?;
        if owner_board != board {
            return Err(WriteError::NotFound(format!(
                "no task `{id}` on board `{board}`"
            )));
        }
        if expected.is_some_and(|expected| expected != card.version) {
            return Err(WriteError::Conflict(root.join(&card.path)));
        }
        let current = change.kind.list(card);
        let mut links = current.to_vec();
        if change.remove {
            links.retain(|id| !change.ids.contains(id));
        } else {
            for id in &change.ids {
                graph.task(id)?;
                if !links.contains(id) {
                    graph.check_edge(change.kind, &card.id, id)?;
                    links.push(id.clone());
                }
            }
        }
        if links != current {
            write_changes(&[self.link_write(root, card, change.kind, &links, &now())?])?;
        }
        Ok(())
    }

    pub fn insert_link(
        &self,
        root: &Path,
        board: &str,
        id: &str,
        after: &str,
        before: &str,
        restrict_to_board: bool,
    ) -> Result<(), WriteError> {
        let cards = self.link_cards(root, board)?;
        let graph = self.link_graph(root, &cards, [id, after, before])?;
        let (owner_board, middle) = graph.task(id)?;
        graph.task(after)?;
        let (successor_board, successor) = graph.task(before)?;
        if restrict_to_board && successor_board != board {
            return Err(WriteError::Invalid(format!(
                "insertion would edit `{before}` on board `{successor_board}`; unset TASKLODE_BOARD to insert across boards"
            )));
        }
        if owner_board != board
            || middle.archived
            || successor.archived
            || id == after
            || id == before
            || after == before
        {
            return Err(WriteError::Invalid(
                "insertion needs three distinct tasks and active tasks to edit".into(),
            ));
        }
        if !successor.blocked_by.iter().any(|id| id == after) {
            return Err(WriteError::Invalid(format!(
                "`{before}` is not waiting for `{after}`"
            )));
        }

        let mut inserted = middle.clone();
        let new_prerequisite = !inserted.blocked_by.iter().any(|id| id == after);
        if new_prerequisite {
            inserted.blocked_by.push(after.into());
        }
        let mut following = successor.clone();
        following.blocked_by.retain(|blocker| blocker != id);
        let mut replaced = false;
        following.blocked_by.retain_mut(|blocker| {
            if blocker != after {
                return true;
            }
            if replaced {
                return false;
            }
            *blocker = id.into();
            replaced = true;
            true
        });
        let proposed = LinkGraph::new(
            graph.cards.values().map(|&(board, card)| {
                let card = if card.id == id {
                    &inserted
                } else if card.id == before {
                    &following
                } else {
                    card
                };
                (board, card)
            }),
            self,
        );
        let kind = LinkKind::BlockedBy;
        if new_prerequisite {
            proposed.check_edge(kind, id, after)?;
        }
        proposed.check_edge(kind, before, id)?;

        let stamp = now();
        let mut writes = Vec::new();
        if new_prerequisite {
            writes.push(self.link_write(root, middle, kind, &inserted.blocked_by, &stamp)?);
        }
        writes.push(self.link_write(root, successor, kind, &following.blocked_by, &stamp)?);
        write_changes(&writes)
    }

    fn link_cards<'a>(
        &'a self,
        root: &'a Path,
        board: &str,
    ) -> Result<Vec<(&'a str, Card)>, WriteError> {
        self.board(board)?;
        let mut cards: Vec<_> = self.repository_cards(root).collect();
        // Keep this board's relative file path for board aliases.
        cards.sort_by_key(|(id, _)| *id == board);
        Ok(cards)
    }

    fn link_graph<'a>(
        &'a self,
        root: &Path,
        cards: &'a [(&str, Card)],
        ids: impl IntoIterator<Item = &'a str>,
    ) -> Result<LinkGraph<'a>, WriteError> {
        let duplicates = duplicate_ids(root, cards.iter().map(|(_, card)| card));
        if let Some(id) = ids.into_iter().find(|id| duplicates.contains(*id)) {
            return Err(duplicate_task_error(id, cards));
        }
        Ok(LinkGraph::new(
            cards
                .iter()
                .filter(|(_, card)| !duplicates.contains(&card.id))
                .map(|(board, card)| (*board, card)),
            self,
        ))
    }

    fn link_write(
        &self,
        root: &Path,
        card: &Card,
        kind: LinkKind,
        links: &[String],
        stamp: &str,
    ) -> Result<(PathBuf, String, String), WriteError> {
        let path = root.join(&card.path);
        let root = root
            .canonicalize()
            .map_err(|error| settings_error(root, &error))?;
        let path = path
            .canonicalize()
            .map_err(|error| settings_error(&path, &error))?;
        if !path.starts_with(root) {
            return Err(WriteError::Invalid(
                "task file resolves outside the repository".into(),
            ));
        }
        let old = fs::read_to_string(&path).map_err(|error| settings_error(&path, &error))?;
        if version(old.as_bytes()) != card.version {
            return Err(WriteError::Conflict(path));
        }
        let mut file =
            TaskFile::parse(&old).map_err(|error| WriteError::Invalid(error.to_string()))?;
        apply_list(
            &mut file,
            kind.key(),
            &links.iter().map(String::as_str).collect::<Vec<_>>(),
        )?;
        stamp_update(&mut file, stamp, self.actor.as_deref())?;
        Ok((path, old, file.to_text()))
    }
}

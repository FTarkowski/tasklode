//! One-shot deadlines, evaluated against UTC on each writable server scan.
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use saphyr::Yaml;
use serde::{Deserialize, Serialize};

use crate::auto_archive::day_number;
use crate::board::{get, scalar};
use crate::{Card, Config, TaskFields, TaskPatch, WriteError};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduledMove {
    pub at: String,
    pub to: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

pub(crate) fn parse_moves(doc: &Yaml) -> Result<Vec<ScheduledMove>, String> {
    let Some(value) = get(doc, "scheduled_moves") else {
        return Ok(vec![]);
    };
    let invalid = "expected scheduled_moves: [{at: ..., to: ..., from: ...}]";
    value
        .as_vec()
        .ok_or(invalid)?
        .iter()
        .map(|item| {
            if item
                .as_mapping()
                .ok_or(invalid)?
                .keys()
                .any(|k| !matches!(k.as_str(), Some("at" | "to" | "from")))
            {
                return Err(invalid.to_owned());
            }
            let field = |key| get(item, key).and_then(scalar).ok_or(invalid);
            Ok(ScheduledMove {
                at: field("at")?,
                to: field("to")?,
                from: item
                    .as_mapping_get("from")
                    .map(|_| field("from"))
                    .transpose()?,
            })
        })
        .collect()
}

// Unix nanoseconds. A date without a clock denotes midnight UTC.
fn instant(value: &str) -> Option<i128> {
    let midnight = day_number(value.get(..10)?)? * 86400;
    let billion = 1_000_000_000;
    if value.len() == 10 {
        return Some(i128::from(midnight) * billion);
    }
    let time = value.get(10..)?.strip_prefix('T')?;
    let pair = |s: &str, max: i64| {
        if s.len() != 2 || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse::<i64>().ok().filter(|n| *n <= max)
    };
    let minutes = |s: &str| {
        let (h, m) = s.split_once(':')?;
        Some(pair(h, 23)? * 60 + pair(m, 59)?)
    };
    let (clock, offset) = if let Some(clock) = time.strip_suffix('Z') {
        (clock, 0)
    } else {
        let (clock, zone) = time.split_at(time.find(['+', '-'])?);
        let sign = if zone.starts_with('-') { -1 } else { 1 };
        (clock, sign * minutes(&zone[1..])?)
    };
    let mut seconds = midnight + (minutes(clock.get(..5)?)? - offset) * 60;
    let mut nanos = 0;
    if clock.len() > 5 {
        let rest = clock.get(5..)?.strip_prefix(':')?;
        let (sec, fraction) = rest.split_once('.').unwrap_or((rest, "0"));
        seconds += pair(sec, 59)?;
        if fraction.len() > 9 || !fraction.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        nanos = fraction.parse::<i128>().ok()? * 10i128.pow(9 - fraction.len() as u32);
    }
    Some(i128::from(seconds) * billion + nanos)
}

fn now() -> i128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as i128
}

pub(crate) fn validate_time(key: &str, value: &str) -> Result<(), WriteError> {
    instant(value).map(|_| ()).ok_or_else(|| {
        WriteError::Invalid(format!(
            "{key} must be YYYY-MM-DD or an ISO timestamp with Z or ±HH:MM"
        ))
    })
}

impl Card {
    pub fn has_started(&self) -> bool {
        self.start
            .as_deref()
            .is_none_or(|s| instant(s).is_some_and(|at| at <= now()))
    }
}

impl ScheduledMove {
    fn due_at(&self, status: &str, now: i128) -> Option<i128> {
        if self.from.as_deref().is_some_and(|from| from != status) {
            return None;
        }
        instant(&self.at).filter(|at| *at <= now)
    }
}

impl Config {
    pub fn run_scheduled_moves(&self, root: &Path) -> (bool, Vec<crate::LinkProblem>) {
        self.run_moves_at(root, now())
    }

    fn run_moves_at(&self, root: &Path, now: i128) -> (bool, Vec<crate::LinkProblem>) {
        let mut writer = self.clone();
        writer.actor = Some("system".into());
        let mut changed = false;
        let mut warnings = Vec::new();
        for board in &self.boards {
            for card in self
                .read_board(root, board)
                .0
                .into_iter()
                .filter(|c| !c.archived)
            {
                let due = |m: &ScheduledMove| m.due_at(&card.status, now);
                let Some((_, next)) = card
                    .scheduled_moves
                    .iter()
                    .filter_map(|m| Some((due(m)?, m)))
                    .max_by_key(|(at, _)| *at)
                else {
                    continue;
                };
                // Discard superseded matching deadlines so the next scan cannot undo this move.
                let remaining = card
                    .scheduled_moves
                    .iter()
                    .filter(|m| due(m).is_none())
                    .cloned()
                    .collect();
                let patch = TaskPatch {
                    version: card.version.clone(),
                    fields: Some(TaskFields {
                        status: Some(next.to.clone()),
                        scheduled_moves: Some(remaining),
                        ..Default::default()
                    }),
                    body: None,
                };
                match writer.edit_task(root, &board.id, &card.id, &patch) {
                    Ok(_) => changed = true,
                    Err(WriteError::Conflict(_) | WriteError::Busy(_)) => {}
                    Err(error) => warnings.push(crate::LinkProblem {
                        path: card.path,
                        error: format!("scheduled move: {error}"),
                        warning: true,
                    }),
                }
            }
        }
        (changed, warnings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempdir::Dir;
    use std::fs;

    #[test]
    fn dates_and_offsets_are_absolute() {
        assert_eq!(instant("1970-01-01"), Some(0));
        assert_eq!(instant("1969-12-31T23:00-01:00"), Some(0));
        assert_eq!(instant("1970-01-01T01:30:00.001+01:30"), Some(1_000_000));
        for bad in [
            "2025-02-29",
            "2026-01-01T11:00",
            "2026-01-01T24:00Z",
            "2026-01-01T00:00+01:60",
            "2026-01-01T12:3😀Z",
        ] {
            assert_eq!(instant(bad), None);
        }
    }

    fn repo(extra: &str, moves: &str) -> (Dir, Config, std::path::PathBuf) {
        let dir = Dir::new();
        fs::create_dir(dir.0.join(".tasklode")).unwrap();
        fs::create_dir(dir.0.join("board")).unwrap();
        fs::write(
            dir.0.join(".tasklode/config.yml"),
            format!(
                "statuses: [todo, doing, done]\nboards: [{{id: main, path: board}}]\n{extra}\n"
            ),
        )
        .unwrap();
        let path = dir.0.join("board/TL-1.md");
        fs::write(&path,format!("---\ntype: task\nid: TL-1\ntitle: Reminder\ntask_status: todo\ncreated: 2020-01-01\nscheduled_moves: {moves}\ncustom: 'keep' # comment\n---\nBody  \n").replace('\n',"\r\n")).unwrap();
        let config = Config::load(&dir.0).unwrap();
        (dir, config, path)
    }

    #[test]
    fn moves_once_at_deadline_and_keeps_future_moves() {
        let (dir, config, path) = repo(
            "",
            "[{at: 2026-01-01T01:00+01:00, to: doing, from: todo}, {at: 2027-01-01, to: done}]",
        );
        let at = instant("2026-01-01").unwrap();
        assert_eq!(config.run_moves_at(&dir.0, at - 1), (false, vec![]));
        assert_eq!(config.run_moves_at(&dir.0, at), (true, vec![]));
        let card = config.task_details(&dir.0, "main", "TL-1").unwrap().card;
        assert_eq!(card.status, "doing");
        assert_eq!(card.updated_by.as_deref(), Some("system"));
        assert!(card.status_since.is_some());
        assert_eq!(card.scheduled_moves.len(), 1);
        let text = fs::read_to_string(path).unwrap();
        assert!(text.contains("custom: 'keep' # comment\r\n"));
        assert!(text.ends_with("---\r\nBody  \r\n"));
    }

    #[test]
    fn latest_matching_overdue_move_wins_even_on_the_next_scan() {
        let (dir, config, _) = repo(
            "",
            "[{at: 2020-02-01, to: doing}, {at: 2020-01-01, to: done}, {at: 2020-03-01, from: done, to: todo}]",
        );
        assert_eq!(config.run_scheduled_moves(&dir.0), (true, vec![]));
        assert_eq!(config.run_scheduled_moves(&dir.0), (false, vec![]));
        assert_eq!(
            config
                .task_details(&dir.0, "main", "TL-1")
                .unwrap()
                .card
                .status,
            "doing"
        );
    }

    #[test]
    fn mismatched_source_leaves_the_schedule_untouched() {
        let (dir, config, path) = repo("", "[{at: 2020-01-01, from: done, to: doing}]");
        let before = fs::read(&path).unwrap();
        assert_eq!(config.run_scheduled_moves(&dir.0), (false, vec![]));
        assert_eq!(fs::read(path).unwrap(), before);
    }

    #[test]
    fn refused_moves_leave_every_byte_untouched() {
        for rule in [
            "locked: true",
            "rules: {human_only: [doing]}",
            "rules: {transitions: {todo: [done]}}",
            "rules: {required_sections: {doing: [Proof]}}",
        ] {
            let (dir, config, path) = repo(rule, "[{at: 2020-01-01, to: doing}]");
            let before = fs::read(&path).unwrap();
            let (changed, warnings) = config.run_scheduled_moves(&dir.0);
            assert!(!changed);
            assert_eq!(warnings.len(), 1);
            assert!(warnings[0].warning);
            assert_eq!(fs::read(path).unwrap(), before);
        }
    }
}

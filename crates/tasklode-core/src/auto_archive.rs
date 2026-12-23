//! Archive tasks that have stayed in a column longer than its `auto_archive_days`.
//!
//! Counting uses calendar dates written in the task file, not a running timer,
//! so a task that passed its date while Tasklode was not running is archived on
//! the next check.

use std::path::Path;

use serde::Serialize;

use crate::WriteError;
use crate::board::{Config, duplicate_ids, sort_cards};
use crate::tasks::{is_date, today};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AutoArchived {
    pub board: String,
    pub id: String,
    pub status: String,
}

impl Config {
    /// Archive every active task whose column deadline has passed; returns what changed.
    pub fn auto_archive(&self, root: &Path) -> Result<Vec<AutoArchived>, WriteError> {
        let today = day_number(&today()).expect("today() is a valid date");
        self.auto_archive_on(root, today)
    }

    pub(crate) fn auto_archive_on(
        &self,
        root: &Path,
        today: i64,
    ) -> Result<Vec<AutoArchived>, WriteError> {
        let has_rule = |def| {
            self.effective(def)
                .statuses
                .iter()
                .any(|s| s.auto_archive_days.is_some())
        };
        if !self.boards.iter().any(has_rule) {
            return Ok(Vec::new());
        }
        // Boards without rules and archived cards still participate in duplicate checks.
        let boards: Vec<_> = self
            .boards
            .iter()
            .map(|def| (def, self.read_board(root, def).0))
            .collect();
        let duplicates = duplicate_ids(root, boards.iter().flat_map(|(_, cards)| cards));
        let mut writer = self.clone();
        writer.actor.get_or_insert_with(|| "system".into());
        let mut archived = Vec::new();
        for (def, mut cards) in boards {
            if !has_rule(def) || self.check_unlocked(def).is_err() {
                continue;
            }
            let options = self.effective(def);
            cards.retain(|card| !card.archived && !duplicates.contains(&card.id));
            sort_cards(&mut cards, options);
            for card in cards {
                let Some(days) = options
                    .statuses
                    .iter()
                    .find(|s| s.id == card.status)
                    .and_then(|s| s.auto_archive_days)
                else {
                    continue;
                };
                // Tasks written before `status_since` existed count from their last change.
                let since = card
                    .status_since
                    .as_deref()
                    .or(card.updated.as_deref())
                    .unwrap_or(&card.created);
                let Some(start) = since.get(..10).and_then(day_number) else {
                    continue;
                };
                if today < start + i64::from(days) {
                    continue;
                }
                match writer.change_archive_state(root, &card, true) {
                    Ok(_) => archived.push(AutoArchived {
                        board: def.id.clone(),
                        id: card.id,
                        status: card.status,
                    }),
                    // Someone else is changing the task; the next check retries.
                    Err(WriteError::Conflict(_) | WriteError::Busy(_)) => {}
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(archived)
    }
}

/// Days since 1970-01-01 for `YYYY-MM-DD` (Howard Hinnant's algorithm).
pub(crate) fn day_number(date: &str) -> Option<i64> {
    if !is_date(date) {
        return None;
    }
    let mut parts = date.splitn(3, '-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempdir::Dir;
    use std::fs;

    fn repo(config: &str) -> Dir {
        let dir = Dir::new();
        for folder in [".tasklode", "board"] {
            fs::create_dir(dir.0.join(folder)).unwrap();
        }
        fs::write(dir.0.join(".tasklode/config.yml"), config).unwrap();
        dir
    }

    fn task(dir: &Dir, id: &str, status: &str, extra: &str) {
        fs::write(
            dir.0.join(format!("board/{id}.md")),
            format!("---\ntype: task\nid: {id}\ntitle: {id}\ntask_status: {status}\ncreated: 2026-11-01\n{extra}---\nBody\n"),
        )
        .unwrap();
    }

    const CONFIG: &str = "statuses:\n  - todo\n  - id: done\n    auto_archive_days: 7\nboards: [{ id: main, path: board }]\n";

    #[test]
    fn auto_archive_respects_locks_but_does_not_enter_a_column() {
        for locked in [false, true] {
            let dir = repo(&format!(
                "{CONFIG}locked: {locked}\nrules: {{human_only: [done]}}\n"
            ));
            task(&dir, "TL-1", "done", "");
            let config = Config::load(&dir.0).unwrap();
            let changed = config
                .auto_archive_on(&dir.0, day_number("2026-12-01").unwrap())
                .unwrap();
            assert_eq!(changed.is_empty(), locked);
            assert_eq!(
                config.load_board(&dir.0, "main").unwrap().cards.len(),
                usize::from(locked)
            );
        }
    }

    #[test]
    fn archived_duplicate_on_another_board_prevents_automatic_writes() {
        let dir =
            repo(&CONFIG.replace("path: board }", "path: board }, { id: other, path: other }"));
        fs::create_dir(dir.0.join("other")).unwrap();
        task(&dir, "TL-1", "done", "");
        task(&dir, "TL-2", "done", "");
        let path = dir.0.join("board/TL-1.md");
        let original = fs::read_to_string(&path).unwrap();
        fs::write(
            dir.0.join("other/copy.md"),
            original.replace("type: task", "type: task\narchived: true"),
        )
        .unwrap();
        let archived = Config::load(&dir.0)
            .unwrap()
            .auto_archive_on(&dir.0, day_number("2026-12-01").unwrap())
            .unwrap();
        assert_eq!(archived.len(), 1);
        assert_eq!(archived[0].id, "TL-2");
        assert_eq!(fs::read_to_string(path).unwrap(), original);
    }

    #[test]
    fn day_number_matches_known_dates() {
        assert_eq!(day_number("1970-01-01"), Some(0));
        assert_eq!(day_number("2000-03-01"), Some(11_017));
        assert_eq!(
            day_number("2026-11-27").unwrap() - day_number("2026-11-20").unwrap(),
            7
        );
        assert_eq!(day_number("2026-13-01"), None);
        assert_eq!(day_number("soon"), None);
    }

    #[test]
    fn archives_after_the_deadline_even_when_checked_late() {
        let dir = repo(CONFIG);
        task(
            &dir,
            "TL-1",
            "done",
            "status_since: \"2026-11-20T10:00:00Z\"\n",
        );
        task(
            &dir,
            "TL-2",
            "done",
            "status_since: \"2026-11-25T10:00:00Z\"\n",
        );
        task(
            &dir,
            "TL-3",
            "todo",
            "status_since: \"2026-01-01T10:00:00Z\"\n",
        );
        let config = Config::load(&dir.0).unwrap();

        // 26 November: no deadline has passed yet.
        assert!(
            config
                .auto_archive_on(&dir.0, day_number("2026-11-26").unwrap())
                .unwrap()
                .is_empty()
        );
        // The laptop was off until 29 November: TL-1 (deadline 27 Nov) goes, TL-2 (2 Dec) stays.
        let archived = config
            .auto_archive_on(&dir.0, day_number("2026-11-29").unwrap())
            .unwrap();
        assert_eq!(
            archived,
            vec![AutoArchived {
                board: "main".into(),
                id: "TL-1".into(),
                status: "done".into()
            }]
        );
        let text = fs::read_to_string(dir.0.join("board/TL-1.md")).unwrap();
        assert!(text.contains("archived: true"), "{text}");
        assert!(text.contains("updated_by: system"), "{text}");
        assert!(text.contains("task_status: done"), "{text}");
        // A second check changes nothing.
        let config = Config::load(&dir.0).unwrap();
        assert!(
            config
                .auto_archive_on(&dir.0, day_number("2026-11-29").unwrap())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn older_tasks_count_from_their_last_update_and_columns_without_days_are_kept() {
        let dir = repo(CONFIG);
        task(&dir, "TL-1", "done", "updated: \"2026-11-28T08:00:00Z\"\n");
        task(&dir, "TL-2", "done", "");
        let config = Config::load(&dir.0).unwrap();
        let archived = config
            .auto_archive_on(&dir.0, day_number("2026-12-01").unwrap())
            .unwrap();
        // TL-2 has only `created` (1 Nov), TL-1 was updated on 28 Nov.
        assert_eq!(
            archived.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            ["TL-2"]
        );

        let off = repo("statuses: [todo, done]\nboards: [{ id: main, path: board }]\n");
        task(&off, "TL-1", "done", "");
        let config = Config::load(&off.0).unwrap();
        assert!(
            config
                .auto_archive_on(&off.0, day_number("2030-01-01").unwrap())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_board_override_controls_its_own_columns() {
        let dir = repo(
            "statuses: [todo, done]\nboards:\n  - id: main\n    path: board\n    statuses:\n      - todo\n      - id: done\n        auto_archive_days: 1\n",
        );
        task(
            &dir,
            "TL-1",
            "done",
            "status_since: \"2026-11-20T10:00:00Z\"\n",
        );
        let config = Config::load(&dir.0).unwrap();
        assert_eq!(
            config
                .auto_archive_on(&dir.0, day_number("2026-11-21").unwrap())
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn a_copy_counts_from_its_own_creation() {
        let dir = repo(CONFIG);
        task(
            &dir,
            "TL-1",
            "done",
            "status_since: \"2020-01-01T10:00:00Z\"\n",
        );
        let config = Config::load(&dir.0).unwrap();
        let copy = config.copy_task(&dir.0, "main", "TL-1", "done").unwrap();
        let today = day_number(&today()).unwrap();
        let config = Config::load(&dir.0).unwrap();
        let archived = config.auto_archive_on(&dir.0, today).unwrap();
        // The old original goes, the fresh copy stays.
        assert_eq!(
            archived.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            ["TL-1"]
        );
        let text = fs::read_to_string(dir.0.join(&copy.path)).unwrap();
        assert!(!text.contains("archived"), "{text}");
    }

    #[test]
    fn invalid_dates_and_changed_files_are_not_archived() {
        let dir = repo(CONFIG);
        task(
            &dir,
            "TL-1",
            "done",
            "status_since: \"2026-02-31T10:00:00Z\"\n",
        );
        let config = Config::load(&dir.0).unwrap();
        assert!(
            config
                .auto_archive_on(&dir.0, day_number("2030-01-01").unwrap())
                .unwrap()
                .is_empty()
        );
        let (_, _, warnings) = config.validate_tasks(&dir.0);
        assert!(
            warnings.iter().any(|w| w.error.contains("status_since")),
            "{warnings:?}"
        );

        // A file changed after the scan is left for the next check.
        task(
            &dir,
            "TL-2",
            "done",
            "status_since: \"2020-01-01T10:00:00Z\"\n",
        );
        let card = config
            .load_board(&dir.0, "main")
            .unwrap()
            .cards
            .into_iter()
            .find(|c| c.id == "TL-2")
            .unwrap();
        task(
            &dir,
            "TL-2",
            "done",
            "status_since: \"2029-12-31T10:00:00Z\"\n",
        );
        assert!(matches!(
            config.change_archive_state(&dir.0, &card, true),
            Err(WriteError::Conflict(_))
        ));
    }

    #[test]
    fn moving_and_restoring_restart_the_count() {
        let dir = repo(CONFIG);
        task(&dir, "TL-1", "todo", "");
        let config = Config::load(&dir.0).unwrap();
        config
            .move_card(&dir.0, "main", "TL-1", "done", crate::CardPosition::Bottom)
            .unwrap();
        let text = fs::read_to_string(dir.0.join("board/TL-1.md")).unwrap();
        assert!(
            text.contains(&format!("status_since: \"{}T", today())),
            "{text}"
        );

        fs::write(
            dir.0.join("board/TL-1.md"),
            text.replace(
                &format!("status_since: \"{}", today()),
                "status_since: \"2026-01-01",
            )
            .replace("---\nBody", "archived: true\n---\nBody"),
        )
        .unwrap();
        let config = Config::load(&dir.0).unwrap();
        config.restore_task(&dir.0, "main", "TL-1").unwrap();
        let text = fs::read_to_string(dir.0.join("board/TL-1.md")).unwrap();
        assert!(!text.contains("archived"), "{text}");
        assert!(
            text.contains(&format!("status_since: \"{}T", today())),
            "{text}"
        );
    }
}

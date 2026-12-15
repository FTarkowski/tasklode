use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::board::duplicate_ids;
use crate::fingerprint::version;
use crate::settings::{quote, rename_if_unchanged, valid_id_prefix};
use crate::tasks::next_after;
use crate::{Card, Config, Edit, TaskFile, WriteError};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Renumbered {
    pub old_id: String,
    pub new_id: String,
    pub old_path: String,
    pub new_path: String,
}

struct Rename {
    report: Renumbered,
    old: String,
    new: String,
}

impl Config {
    /// Repair duplicate IDs across the repository, including archived tasks.
    pub fn renumber(&self, root: &Path, dry_run: bool) -> Result<Vec<Renumbered>, WriteError> {
        let lock_path = root.join(".tasklode/renumber.tasklode-tmp");
        if !dry_run && lock_path.exists() {
            return Err(WriteError::Busy(lock_path));
        }
        let (mut participants, mut renames) = self.plan_renumber(root)?;
        if !dry_run && !renames.is_empty() {
            let lock = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
                .map_err(|error| {
                    if error.kind() == std::io::ErrorKind::AlreadyExists {
                        WriteError::Busy(lock_path.clone())
                    } else {
                        WriteError::File(format!("{}: {error}", lock_path.display()))
                    }
                })?;
            let result = (|| {
                // A competing repair may have completed before we acquired the lock.
                (participants, renames) = self.plan_renumber(root)?;
                apply_renumber(root, &participants, &renames)
            })();
            drop(lock);
            let cleanup = fs::remove_file(&lock_path);
            result?;
            cleanup
                .map_err(|error| WriteError::File(format!("{}: {error}", lock_path.display())))?;
        }
        Ok(renames.into_iter().map(|rename| rename.report).collect())
    }

    fn plan_renumber(&self, root: &Path) -> Result<(Vec<Card>, Vec<Rename>), WriteError> {
        let mut cards: Vec<_> = self
            .boards
            .iter()
            .flat_map(|board| self.read_board(root, board).0)
            .collect();
        let duplicates = duplicate_ids(root, &cards);
        cards.retain(|card| duplicates.contains(&card.id));
        cards.sort_by(|a, b| (&a.created, &a.path).cmp(&(&b.created, &b.path)));
        let mut seen_paths = HashSet::new();
        cards.retain(|card| {
            let path = root.join(&card.path);
            seen_paths.insert(path.canonicalize().unwrap_or(path))
        });
        let mut seen_ids = HashSet::new();
        let losers: Vec<_> = cards
            .iter()
            .filter(|card| !seen_ids.insert(card.id.as_str()))
            .collect();
        if losers.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }

        let mut number = self.task_numbers(root).0;
        let mut renames = Vec::new();
        for card in losers {
            let source = root.join(&card.path);
            let metadata =
                fs::symlink_metadata(&source).map_err(|_| WriteError::Conflict(source.clone()))?;
            if !metadata.is_file() {
                return Err(WriteError::Refused(format!(
                    "{}: renumbering requires a regular task file",
                    card.path
                )));
            }
            let old = read_snapshot(root, card)?;
            let mut file = TaskFile::parse(&old).map_err(|e| WriteError::Invalid(e.to_string()))?;
            number = next_after(number)?;
            let id = format!("{}-{number}", self.id_prefix);
            let relative = Path::new(&card.path);
            let name = relative
                .file_stem()
                .and_then(|name| name.to_str())
                .ok_or_else(|| WriteError::Invalid(format!("{}: missing filename", card.path)))?;
            let slug = name
                .split_once('-')
                .filter(|(prefix, _)| valid_id_prefix(prefix))
                .and_then(|(_, rest)| rest.split_once('-'))
                .filter(|(digits, _)| {
                    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
                })
                .map_or(name, |(_, slug)| slug);
            let destination = if name == card.id {
                relative.with_file_name(format!("{id}.md"))
            } else {
                relative.with_file_name(format!("{id}-{slug}.md"))
            };
            check_destination(&root.join(&destination))?;
            // Links store only IDs. Every reference to a duplicated ID is ambiguous
            // and stays with the task that keeps that ID.
            for (key, value) in [
                ("id", id.clone()),
                (
                    "updated_by",
                    quote(self.actor.as_deref().unwrap_or("system")),
                ),
            ] {
                file.apply(Edit::Set { key, value: &value })
                    .map_err(|e| WriteError::Invalid(format!("{}: {e}", card.path)))?;
            }
            renames.push(Rename {
                new: file.to_text(),
                old,
                report: Renumbered {
                    old_id: card.id.clone(),
                    new_id: id,
                    old_path: card.path.clone(),
                    new_path: destination
                        .to_string_lossy()
                        .replace(std::path::MAIN_SEPARATOR, "/"),
                },
            });
        }
        Ok((cards, renames))
    }
}

fn read_snapshot(root: &Path, card: &Card) -> Result<String, WriteError> {
    let path = root.join(&card.path);
    match fs::read_to_string(&path) {
        Ok(text) if version(text.as_bytes()) == card.version => Ok(text),
        _ => Err(WriteError::Conflict(path)),
    }
}

fn check_destination(path: &Path) -> Result<(), WriteError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(WriteError::Conflict(path.into())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(WriteError::File(format!("{}: {error}", path.display()))),
    }
}

fn apply_renumber(
    root: &Path,
    participants: &[Card],
    renames: &[Rename],
) -> Result<(), WriteError> {
    for card in participants {
        read_snapshot(root, card)?;
    }
    for (index, rename) in renames.iter().enumerate() {
        let source = root.join(&rename.report.old_path);
        let destination = root.join(&rename.report.new_path);
        if let Err(error) = rename_if_unchanged(&source, &destination, &rename.old, &rename.new) {
            let failures: Vec<_> = renames[..index]
                .iter()
                .rev()
                .filter_map(|previous| {
                    rename_if_unchanged(
                        &root.join(&previous.report.new_path),
                        &root.join(&previous.report.old_path),
                        &previous.new,
                        &previous.old,
                    )
                    .err()
                })
                .map(|error| error.to_string())
                .collect();
            return if failures.is_empty() {
                Err(error)
            } else {
                Err(WriteError::File(format!(
                    "{error}; could not roll back: {}",
                    failures.join(", ")
                )))
            };
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempdir::Dir;

    const TASK: &str = "\u{feff}---\r\ntype: task\r\nid: TL-13 # keep\r\ntitle: Fixture\r\ntask_status: todo\r\ncreated: 2026-01-02\r\ncustom: { nested: true }\r\nupdated_by: old # keep\r\n---\r\n\r\nBody with spaces  ";

    fn repo() -> Dir {
        let dir = Dir::new();
        for folder in [".tasklode", "board", "other"] {
            fs::create_dir(dir.0.join(folder)).unwrap();
        }
        fs::write(
            dir.0.join(".tasklode/config.yml"),
            "statuses: [todo]\nboards: [{ id: main, path: board }, { id: other, path: other }]\n",
        )
        .unwrap();
        dir
    }

    #[test]
    fn keeps_earliest_then_sorts_by_path_and_allocates_above_archived_ids() {
        let mut results = Vec::new();
        let paths = ["board/TL-13-b.md", "board/TL-13-a.md", "board/TL-13-z.md"];
        for order in [[0, 1, 2], [2, 1, 0]] {
            let dir = repo();
            for index in order {
                let text = if index == 2 {
                    TASK.replace("2026-01-02", "2026-01-01")
                } else {
                    TASK.to_owned()
                };
                fs::write(dir.0.join(paths[index]), text).unwrap();
            }
            fs::write(
                dir.0.join("other/OLD-51-archive.md"),
                TASK.replace("TL-13", "OLD-51")
                    .replace("custom:", "archived: true\r\ncustom:"),
            )
            .unwrap();
            let config = Config::load(&dir.0).unwrap();
            let preview = config.renumber(&dir.0, true).unwrap();
            assert!(paths.iter().all(|path| dir.0.join(path).exists()));
            let report = config.renumber(&dir.0, false).unwrap();
            assert_eq!(report, preview);
            assert_eq!(report[0].new_path, "board/TL-52-a.md");
            assert_eq!(report[1].new_path, "board/TL-53-b.md");
            assert_eq!(
                fs::read_to_string(dir.0.join(&report[0].new_path)).unwrap(),
                TASK.replace("TL-13", "TL-52")
                    .replace("old # keep", "system # keep"),
            );
            assert_eq!(
                fs::read_to_string(dir.0.join(paths[2])).unwrap(),
                TASK.replace("2026-01-02", "2026-01-01"),
            );
            assert!(config.renumber(&dir.0, false).unwrap().is_empty());
            results.push(report);
        }
        assert_eq!(results[0], results[1]);
    }

    #[test]
    fn ambiguous_links_keep_pointing_at_the_winner_including_on_renamed_archived_tasks() {
        let dir = repo();
        let archived = TASK.replace(
            "custom:",
            "archived: true\r\nblocked_by: [TL-13]\r\ncustom:",
        );
        let other = TASK.replace("TL-13", "TL-12").replace(
            "custom:",
            "blocked_by: [TL-13]\r\nnext_steps:\r\n  - TL-13 # keep\r\ncustom:",
        );
        fs::write(dir.0.join("board/TL-13-a.md"), TASK).unwrap();
        fs::write(dir.0.join("board/TL-13-z.md"), &archived).unwrap();
        fs::write(dir.0.join("other/TL-12-links.md"), &other).unwrap();
        let config = Config::load(&dir.0).unwrap();
        let report = config.renumber(&dir.0, false).unwrap();
        assert_eq!(report[0].new_id, "TL-14");
        assert_eq!(
            fs::read_to_string(dir.0.join("other/TL-12-links.md")).unwrap(),
            other,
        );
        assert_eq!(
            fs::read_to_string(dir.0.join("board/TL-14-z.md")).unwrap(),
            archived
                .replace("id: TL-13", "id: TL-14")
                .replace("old # keep", "system # keep"),
        );
        assert_eq!(
            config
                .load_board_with_archive_state(&dir.0, "main", true)
                .unwrap()
                .cards[0]
                .blocked_by,
            ["TL-13"]
        );
    }

    #[test]
    fn refuses_changed_snapshots_and_rolls_back_after_a_destination_conflict() {
        let dir = repo();
        let first = dir.0.join("board/TL-13-a.md");
        let second = dir.0.join("board/TL-13-b.md");
        let third = dir.0.join("board/TL-13-c.md");
        for path in [&first, &second, &third] {
            fs::write(path, TASK).unwrap();
        }
        let config = Config::load(&dir.0).unwrap();
        let (cards, plan) = config.plan_renumber(&dir.0).unwrap();
        let changed = format!("{TASK}\r\nexternal edit");
        fs::write(&first, &changed).unwrap();
        assert_eq!(
            apply_renumber(&dir.0, &cards, &plan),
            Err(WriteError::Conflict(first.clone()))
        );
        assert_eq!(fs::read_to_string(&first).unwrap(), changed);
        fs::write(&first, TASK).unwrap();

        let occupied = dir.0.join(&plan[1].report.new_path);
        fs::write(&occupied, "external file").unwrap();
        assert_eq!(
            apply_renumber(&dir.0, &cards, &plan),
            Err(WriteError::Conflict(occupied.clone()))
        );
        assert_eq!(fs::read_to_string(occupied).unwrap(), "external file");
        assert!(!dir.0.join(&plan[0].report.new_path).exists());
        assert_eq!(fs::read_to_string(second).unwrap(), TASK);
        assert_eq!(fs::read_to_string(third).unwrap(), TASK);
    }
}

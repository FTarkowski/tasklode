//! Creating task files and archiving a column.

use std::fs;
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::board::{BoardDef, Config};
use crate::edit::Edit;
use crate::settings::{WriteError, quote, write_if_unchanged};
use crate::{Card, TaskFile};

/// Fields of a task created from the board.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewTask {
    pub title: String,
    pub status: String,
    pub priority: Option<String>,
    #[serde(default)]
    pub assignees: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub due: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Created {
    pub id: String,
    pub path: String,
}

const TITLE_MAX: usize = 200;
const DESCRIPTION_MAX: usize = 20_000;

impl Config {
    /// Write a new task file `<ID>-<slug>.md` into the board folder.
    pub fn create_task(
        &self,
        root: &Path,
        board: &str,
        task: &NewTask,
    ) -> Result<Created, WriteError> {
        let invalid = |m: String| Err(WriteError::Invalid(m));
        let def = self.board(board)?;
        let title = task.title.trim();
        if title.is_empty() || title.chars().count() > TITLE_MAX || title.contains(['\n', '\r']) {
            return invalid("title must be one line of 1 to 200 characters".into());
        }
        if !self.statuses.iter().any(|s| s.id == task.status) {
            return invalid(format!("no status `{}`", task.status));
        }
        if let Some(p) = &task.priority
            && !self.priorities.is_empty()
            && !self.priorities.contains(p)
        {
            return invalid(format!("unknown priority `{p}`"));
        }
        let (users, _) = crate::board::load_users(root);
        if let Some(a) = task
            .assignees
            .iter()
            .find(|a| !users.iter().any(|u| &u.id == *a))
        {
            return invalid(format!("unknown user `{a}`"));
        }
        let tags: Vec<&str> = task
            .tags
            .iter()
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
            .collect();
        if tags.iter().any(|t| t.contains(['\n', '\r'])) {
            return invalid("tags must be one line each".into());
        }
        if let Some(d) = &task.due
            && !is_date(d)
        {
            return invalid("due must be a date like 2026-12-31".into());
        }
        let description = task
            .description
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty());
        if description.is_some_and(|d| d.chars().count() > DESCRIPTION_MAX) {
            return invalid("description is too long".into());
        }

        let id = format!("{}-{}", self.id_prefix, self.next_number(root));
        let list = |items: &[&str]| {
            let quoted: Vec<String> = items.iter().map(|i| quote(i)).collect();
            format!("[{}]", quoted.join(", "))
        };
        let mut text = format!(
            "---\ntype: task\nid: {id}\ntitle: {}\n{}: {}\n",
            quote(title),
            self.status_field,
            quote(&task.status)
        );
        if !task.assignees.is_empty() {
            let a: Vec<&str> = task.assignees.iter().map(String::as_str).collect();
            text += &format!("assignees: {}\n", list(&a));
        }
        if let Some(p) = &task.priority {
            text += &format!("priority: {}\n", quote(p));
        }
        if !tags.is_empty() {
            text += &format!("tags: {}\n", list(&tags));
        }
        if let Some(d) = &task.due {
            text += &format!("due: {d}\n");
        }
        text += &format!("created: {}\n---\n", today());
        if let Some(d) = description {
            text += &format!("\n## Description\n\n{d}\n");
        }
        // The file must read back as a valid card before it is written.
        self.card(String::new(), &text)
            .map_err(WriteError::Invalid)?;

        let rel = def.path.join(format!("{id}-{}.md", slug(title)));
        let path = root.join(&rel);
        let file_err = |e: std::io::Error| WriteError::File(format!("{}: {e}", path.display()));
        fs::create_dir_all(root.join(&def.path)).map_err(file_err)?;
        // create_new: never overwrite an existing file.
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(file_err)?;
        f.write_all(text.as_bytes())
            .and_then(|_| f.sync_all())
            .map_err(file_err)?;
        Ok(Created {
            id,
            path: rel.to_string_lossy().replace('\\', "/"),
        })
    }

    /// Set `archived: true` on every task of `status` in `board`; returns how many.
    pub fn archive_column(
        &self,
        root: &Path,
        board: &str,
        status: &str,
    ) -> Result<usize, WriteError> {
        let def = self.board(board)?;
        let cards: Vec<Card> = self
            .read_board(root, def)
            .0
            .into_iter()
            .filter(|c| c.status == status && !c.archived)
            .collect();
        for card in &cards {
            let path = root.join(&card.path);
            let text = fs::read_to_string(&path)
                .map_err(|e| WriteError::File(format!("{}: {e}", path.display())))?;
            let mut file = TaskFile::parse(&text).map_err(|e| WriteError::File(e.to_string()))?;
            let set = Edit::Set {
                key: "archived",
                value: "true",
            };
            file.apply(set)
                .map_err(|e| WriteError::File(format!("{}: {e}", card.path)))?;
            write_if_unchanged(&path, &text, &file.to_text())?;
        }
        Ok(cards.len())
    }

    fn board(&self, id: &str) -> Result<&BoardDef, WriteError> {
        self.boards
            .iter()
            .find(|b| b.id == id)
            .ok_or_else(|| WriteError::Invalid(format!("no board `{id}`")))
    }

    /// Highest number used with the ID prefix on any board (archived and
    /// invalid files included, by file name), plus one.
    fn next_number(&self, root: &Path) -> u64 {
        let prefix = format!("{}-", self.id_prefix);
        let number = |s: &str| -> Option<u64> {
            let digits: String = s
                .strip_prefix(&prefix)?
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            digits.parse().ok()
        };
        self.boards
            .iter()
            .flat_map(|b| {
                let (cards, invalid) = self.read_board(root, b);
                let ids = cards.into_iter().filter_map(move |c| number(&c.id));
                let names = invalid
                    .into_iter()
                    .filter_map(move |i| number(i.path.rsplit('/').next().unwrap_or_default()));
                ids.chain(names).collect::<Vec<_>>()
            })
            .max()
            .unwrap_or(0)
            + 1
    }
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        && (1..=12).contains(&s[5..7].parse::<u8>().unwrap_or(0))
        && (1..=31).contains(&s[8..10].parse::<u8>().unwrap_or(0))
}

/// File-name part from a title: lowercase ASCII letters and digits joined by `-`.
fn slug(title: &str) -> String {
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
        "task".into()
    } else {
        out.into()
    }
}

/// Today's date in UTC as YYYY-MM-DD.
// shortcut: UTC, not the local date; switch to the local zone if users near midnight notice.
fn today() -> String {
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
    fn slugs_and_dates() {
        assert_eq!(slug("Zażółć gęślą jaźń: v2!"), "zazolc-gesla-jazn-v2");
        assert_eq!(slug("???"), "task");
        assert_eq!(civil_date(0), "1970-01-01");
        assert_eq!(civil_date(20_797), "2026-12-10");
        assert_eq!(civil_date(11_016), "2000-02-29");
        assert!(is_date("2026-12-31") && !is_date("2026-13-01") && !is_date("26-12-31"));
    }
}

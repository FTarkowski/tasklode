//! Translate task lists to ordinary task creation requests.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::board::{Config, load_users};
use crate::{Created, NewTask, WriteError};

#[derive(Clone, Copy)]
pub enum ImportFormat {
    Gfm,
    Csv,
    TodoTxt,
}

#[derive(Default, Serialize)]
pub struct ImportReport {
    pub dry_run: bool,
    pub columns: BTreeMap<String, usize>,
    pub created: Vec<Created>,
    pub unknown_columns: Vec<String>,
    pub skipped: Vec<ImportIssue>,
    pub problems: Vec<ImportIssue>,
}

#[derive(Serialize)]
pub struct ImportIssue {
    pub line: usize,
    pub source: String,
    pub reason: String,
}

type Item = (usize, Result<NewTask, String>);

impl Config {
    pub fn import(
        &self,
        root: &Path,
        board: &str,
        source: &Path,
        format: ImportFormat,
        status: Option<&str>,
        dry_run: bool,
    ) -> Result<ImportReport, WriteError> {
        let board = self.board(board)?;
        if let Some(status) = status {
            self.validate_status(status)?;
        }
        let source = fs::read_to_string(source)
            .map_err(|error| WriteError::File(format!("{}: {error}", source.display())))?;
        let source = source.trim_start_matches('\u{feff}');
        let mut report = ImportReport {
            dry_run,
            ..Default::default()
        };
        let open = &self.statuses[0].id;
        let done = self
            .statuses
            .iter()
            .find(|column| self.done_statuses.contains(&column.id));
        let column = |complete| {
            status
                .or_else(|| {
                    if complete {
                        done.map(|column| column.id.as_str())
                    } else {
                        Some(open)
                    }
                })
                .map(str::to_owned)
                .ok_or_else(|| "no done column is configured (use --status)".to_owned())
        };
        let items = match format {
            ImportFormat::Gfm => {
                let (users, _) = load_users(root);
                let members = users.iter().map(|user| user.id.as_str()).collect();
                gfm(source, &self.areas, &members, column)
            }
            ImportFormat::Csv => {
                let mut items = csv(source, &mut report.unknown_columns);
                for (_, item) in &mut items {
                    if let Ok(task) = item {
                        if let Some(status) = status {
                            task.status = status.into();
                        } else if task.status.is_empty() {
                            task.status.clone_from(open);
                        }
                    }
                }
                items
            }
            ImportFormat::TodoTxt => source
                .lines()
                .enumerate()
                .filter(|(_, line)| !line.trim().is_empty())
                .map(|(i, line)| (i + 1, todo_txt(line, &self.priorities, &column)))
                .collect(),
        };

        let mut titles: HashSet<_> = self
            .read_board(root, board)
            .0
            .into_iter()
            .map(|card| card.title.trim().to_owned())
            .collect();
        let preview_id = format!("{}-1", self.id_prefix);
        let source_lines: Vec<_> = source.lines().collect();
        for (line, item) in items {
            let issue = |reason| ImportIssue {
                line,
                source: source_lines
                    .get(line - 1)
                    .copied()
                    .unwrap_or_default()
                    .into(),
                reason,
            };
            let result = item.and_then(|task| {
                let title = task.title.trim();
                if titles.contains(title) {
                    report
                        .skipped
                        .push(issue(format!("title already exists on the board: {title}")));
                    return Ok(());
                }
                if dry_run {
                    self.render_new_task(root, &task, &preview_id)
                        .map_err(|e| e.to_string())?;
                } else {
                    // shortcut: reuse normal ID allocation per item, use a shared allocator if large batches become slow.
                    let created = self
                        .create_task(root, &board.id, &task)
                        .map_err(|e| e.to_string())?;
                    report.created.push(created);
                }
                titles.insert(title.to_owned());
                *report.columns.entry(task.status).or_default() += 1;
                Ok(())
            });
            if let Err(reason) = result {
                report.problems.push(issue(reason));
            }
        }
        Ok(report)
    }
}

struct ChecklistItem<'a> {
    line: usize,
    indent: usize,
    title: &'a str,
    complete: bool,
    heading: &'a str,
    body: Vec<&'a str>,
}

fn gfm(
    source: &str,
    areas: &[String],
    members: &HashSet<&str>,
    column: impl Fn(bool) -> Result<String, String>,
) -> Vec<Item> {
    let mut items = Vec::new();
    let mut heading = "";
    let mut current: Option<ChecklistItem> = None;
    let mut fence: Option<(char, usize)> = None;
    let mut comment = false;
    let finish = |ChecklistItem {
                      line,
                      indent,
                      title,
                      complete,
                      heading,
                      body,
                  }: ChecklistItem| {
        let task = (|| {
            let mut task = NewTask {
                status: column(complete)?,
                ..Default::default()
            };
            let mut plain_title = String::new();
            for chunk in title.split_inclusive(char::is_whitespace) {
                let word = chunk.trim_end();
                let token = word
                    .trim_start_matches(['(', '['])
                    .trim_end_matches([',', ';', ')', ']', '.', '!', '?']);
                if let Some(date) = token
                    .strip_prefix("due:")
                    .or_else(|| iso_date(token).then_some(token))
                {
                    set_due(&mut task, date)?;
                } else if let Some(member) = members.get(word).or_else(|| members.get(token)) {
                    push_unique(&mut task.assignees, member);
                } else {
                    plain_title.push_str(chunk);
                }
            }
            task.title = plain_title.trim().into();
            if areas.iter().any(|area| area == heading) {
                task.area = Some(heading.to_owned());
            } else if !heading.is_empty() {
                task.tags.push(heading.to_owned());
            }
            if let Some(last) = body.iter().rposition(|line| !line.trim().is_empty()) {
                let padding = body[..=last]
                    .iter()
                    .filter(|line| !line.trim().is_empty())
                    .map(|line| indentation(line))
                    .min()
                    .unwrap_or(indent);
                task.body = Some(
                    body[..=last]
                        .iter()
                        .map(|line| {
                            if line.trim().is_empty() {
                                ""
                            } else {
                                &line[padding..]
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                        + "\n",
                );
            }
            Ok(task)
        })();
        (line, task)
    };

    let mut lines = source.lines().enumerate().peekable();
    while let Some((i, line)) = lines.next() {
        let text = line.trim();
        let indent = indentation(line);
        if !text.is_empty() && current.as_ref().is_some_and(|item| indent <= item.indent) {
            fence = None;
            comment = false;
        }
        if comment {
            if let Some(item) = &mut current {
                item.body.push(line);
            }
            comment = !text.contains("-->");
            continue;
        }
        let marker = text.chars().next().filter(|c| matches!(c, '`' | '~'));
        let run = marker.map_or(0, |c| text.chars().take_while(|ch| *ch == c).count());
        if let Some((c, len)) = fence {
            if let Some(item) = &mut current {
                item.body.push(line);
            }
            if marker == Some(c) && run >= len && text[run..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        let item = text.strip_prefix("- [").and_then(|value| {
            let (mark, title) = value.split_once(']')?;
            if !title.is_empty() && !title.starts_with(char::is_whitespace) {
                return None;
            }
            match mark {
                " " => Some((false, title.trim())),
                "x" | "X" => Some((true, title.trim())),
                _ => None,
            }
        });
        if item.is_none()
            && let Some(item) = &mut current
            && (text.is_empty() || indent > item.indent)
        {
            item.body.push(line);
            comment = text.starts_with("<!--") && !text.contains("-->");
            if let Some(marker) = marker.filter(|_| run >= 3) {
                fence = Some((marker, run));
            }
            continue;
        }
        if let Some(previous) = current.take() {
            items.push(finish(previous));
        }
        if let Some((complete, title)) = item {
            current = Some(ChecklistItem {
                line: i + 1,
                indent,
                title,
                complete,
                heading,
                body: Vec::new(),
            });
        } else if text.starts_with("<!--") {
            comment = !text.contains("-->");
        } else if let Some(name) = markdown_heading(text) {
            heading = name;
        } else if let Some(marker) = marker.filter(|_| run >= 3) {
            fence = Some((marker, run));
            items.push((
                i + 1,
                Err("fenced block is outside a checklist item".into()),
            ));
        } else if !text.is_empty() {
            if indent <= 3
                && lines
                    .next_if(|(_, next)| {
                        let underline = next.trim();
                        indentation(next) <= 3
                            && matches!(underline.as_bytes().first(), Some(b'=' | b'-'))
                            && underline
                                .bytes()
                                .all(|byte| byte == underline.as_bytes()[0])
                    })
                    .is_some()
            {
                heading = text;
            } else {
                items.push((i + 1, Err("expected a checklist item or heading".into())));
            }
        }
    }
    if let Some(last) = current {
        items.push(finish(last));
    }
    items
}

fn markdown_heading(line: &str) -> Option<&str> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    let name = line[level..].strip_prefix([' ', '\t'])?.trim();
    let heading = name.trim_end_matches('#');
    let heading = if heading.ends_with(char::is_whitespace) {
        heading.trim_end()
    } else {
        name
    };
    ((1..=6).contains(&level) && !heading.is_empty()).then_some(heading)
}

fn indentation(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

fn iso_date(word: &str) -> bool {
    word.len() == 10
        && word.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}

fn set_due(task: &mut NewTask, date: &str) -> Result<(), String> {
    if task.due.as_ref().is_some_and(|existing| existing != date) {
        return Err("multiple different due dates".into());
    }
    task.due = Some(date.into());
    Ok(())
}

fn push_unique(list: &mut Vec<String>, value: &str) {
    if !list.iter().any(|item| item == value) {
        list.push(value.to_owned());
    }
}

fn todo_txt(
    line: &str,
    priorities: &[String],
    column: &impl Fn(bool) -> Result<String, String>,
) -> Result<NewTask, String> {
    let mut words = line.split_whitespace().peekable();
    let complete = words.next_if_eq(&"x").is_some();
    let mut task = NewTask {
        status: column(complete)?,
        ..Default::default()
    };
    if complete {
        words.next_if(|word| iso_date(word));
    }
    if let Some(priority) =
        words.next_if(|word| matches!(word.as_bytes(), [b'(', b'A'..=b'Z', b')']))
    {
        let mapped = match priority {
            "(A)" => "critical",
            "(B)" => "high",
            "(C)" => "medium",
            _ => "",
        };
        task.priority = priorities.iter().find(|id| id.as_str() == mapped).cloned();
    }
    words.next_if(|word| iso_date(word));
    let mut title = Vec::new();
    for word in words {
        if let Some(tag) = word.strip_prefix(['+', '@']).filter(|tag| !tag.is_empty()) {
            push_unique(&mut task.tags, tag);
        } else if let Some(date) = word.strip_prefix("due:") {
            set_due(&mut task, date)?;
        } else {
            title.push(word);
        }
    }
    task.title = title.join(" ");
    Ok(task)
}

const CSV_FIELDS: [&str; 8] = [
    "title",
    "status",
    "assignees",
    "priority",
    "tags",
    "due",
    "area",
    "body",
];

fn csv(source: &str, unknown: &mut Vec<String>) -> Vec<Item> {
    let mut records = csv_records(source).into_iter();
    let Some((line, Ok(header))) = records.next() else {
        return vec![(
            1,
            Err("expected a valid CSV header with a title column".into()),
        )];
    };
    let header: Vec<_> = header.iter().map(|field| field.trim()).collect();
    if !header.contains(&"title") || header.iter().collect::<HashSet<_>>().len() != header.len() {
        return vec![(
            line,
            Err("CSV header needs a title column and unique names".into()),
        )];
    }
    unknown.extend(
        header
            .iter()
            .filter(|key| !CSV_FIELDS.contains(key))
            .map(|key| (*key).to_owned()),
    );
    records
        .map(|(line, row)| {
            (
                line,
                row.and_then(|row| {
                    if row.len() != header.len() {
                        return Err(format!(
                            "expected {} columns, found {}",
                            header.len(),
                            row.len()
                        ));
                    }
                    let mut task = NewTask::default();
                    for (key, value) in header.iter().zip(row) {
                        let trimmed = value.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let list = || {
                            trimmed
                                .split([',', ';'])
                                .map(str::trim)
                                .filter(|value| !value.is_empty())
                                .map(str::to_owned)
                                .collect()
                        };
                        match *key {
                            "title" => task.title = value,
                            "status" => task.status = trimmed.into(),
                            "assignees" => task.assignees = list(),
                            "priority" => task.priority = Some(trimmed.into()),
                            "tags" => task.tags = list(),
                            "due" => task.due = Some(trimmed.into()),
                            "area" => task.area = Some(trimmed.into()),
                            "body" => task.body = Some(value),
                            _ => {}
                        }
                    }
                    Ok(task)
                }),
            )
        })
        .collect()
}

fn csv_records(source: &str) -> Vec<(usize, Result<Vec<String>, String>)> {
    #[derive(PartialEq)]
    enum Field {
        Start,
        Bare,
        Quoted,
        Closed,
        Invalid,
    }

    let mut state = Field::Start;
    let mut line = 1;
    let mut start = 1;
    let mut value = String::new();
    let mut row = Vec::new();
    let mut records = Vec::new();
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        let newline = c == '\n' || c == '\r' && chars.peek() == Some(&'\n');
        if c == '\n' || newline && state != Field::Quoted {
            line += 1;
        }
        if state == Field::Quoted {
            if c == '"' {
                state = Field::Closed;
            } else {
                value.push(c);
            }
        } else if newline {
            if c == '\r' {
                chars.next();
            }
            if state == Field::Invalid {
                records.push((start, Err("invalid CSV quoting".into())));
                value.clear();
                row.clear();
            } else if state != Field::Start || !row.is_empty() {
                row.push(std::mem::take(&mut value));
                records.push((start, Ok(std::mem::take(&mut row))));
            }
            start = line;
            state = Field::Start;
        } else if state != Field::Invalid {
            match (c, &state) {
                ('"', Field::Start) => state = Field::Quoted,
                ('"', Field::Closed) => {
                    value.push('"');
                    state = Field::Quoted;
                }
                (',', _) => {
                    row.push(std::mem::take(&mut value));
                    state = Field::Start;
                }
                ('"', _) | (_, Field::Closed) => state = Field::Invalid,
                _ => {
                    value.push(c);
                    state = Field::Bare;
                }
            }
        }
    }
    match state {
        Field::Quoted => records.push((start, Err("unterminated quoted CSV field".into()))),
        Field::Invalid => records.push((start, Err("invalid CSV quoting".into()))),
        Field::Start if row.is_empty() => {}
        _ => {
            row.push(value);
            records.push((start, Ok(row)));
        }
    }
    records
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gfm_ignores_hidden_items_and_keeps_heading_and_title_spacing() {
        let source = "Platform\n========\n<!--\n- [ ] Hidden\n-->\n- [ ] Keep  spacing @sam\n  ```md\n  - [x] Example\n  ```\n";
        let items = gfm(
            source,
            &["Platform".into()],
            &HashSet::from(["@sam"]),
            |_| Ok("todo".into()),
        );
        let [(line, Ok(task))] = items.as_slice() else {
            panic!("expected exactly one checklist task: {items:?}");
        };
        assert_eq!(
            (*line, task.title.as_str(), task.area.as_deref()),
            (6, "Keep  spacing", Some("Platform"))
        );
        assert_eq!(task.assignees, ["@sam"]);
        assert_eq!(task.body.as_deref(), Some("```md\n- [x] Example\n```\n"));
    }
}

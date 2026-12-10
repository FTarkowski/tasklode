use std::fmt::Display;
use std::io::{self, IsTerminal, Write};

use tasklode_core::{Card, TaskDetails, WriteError};

pub fn emit(output: impl Display) -> Result<(), WriteError> {
    writeln!(io::stdout().lock(), "{output}").map_err(|e| WriteError::File(format!("stdout: {e}")))
}

pub fn report_error(message: &str) {
    eprintln!("error: {}", single_line(message));
}

pub fn single_line(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

pub fn table(cards: &[Card]) -> String {
    let mut rows = vec![["ID", "STATUS", "PRIORITY", "ASSIGNEES", "TITLE"].map(str::to_owned)];
    rows.extend(cards.iter().map(|card| {
        [
            single_line(&card.id),
            single_line(&card.status),
            single_line(card.priority.as_deref().unwrap_or("-")),
            single_line(&list(&card.assignees)),
            single_line(&card.title),
        ]
    }));
    let widths: [usize; 4] = std::array::from_fn(|i| {
        rows.iter()
            .map(|row| row[i].chars().count())
            .max()
            .unwrap_or(0)
    });
    let title_width = if io::stdout().is_terminal() {
        terminal_width().saturating_sub(widths.iter().sum::<usize>() + 2 * widths.len())
    } else {
        60
    };
    rows.into_iter()
        .map(|[id, status, priority, assignees, title]| {
            let [id_width, status_width, priority_width, assignees_width] = widths;
            format!(
                "{id:id_width$}  {status:status_width$}  {priority:priority_width$}  \
                 {assignees:assignees_width$}  {}",
                truncate(&title, title_width),
            )
            .trim_end()
            .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// shortcut: widths count Unicode characters, use a display-width library for wide glyphs and combining marks.
fn truncate(value: &str, width: usize) -> String {
    if value.chars().count() <= width {
        value.to_owned()
    } else if width == 0 {
        String::new()
    } else {
        value.chars().take(width - 1).chain(['…']).collect()
    }
}

fn terminal_width() -> usize {
    #[cfg(unix)]
    {
        let mut size = libc::winsize {
            ws_row: 0,
            ws_col: 0,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // The ioctl only fills the winsize structure for the stdout descriptor.
        if unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut size) } == 0
            && size.ws_col > 0
        {
            return size.ws_col.into();
        }
    }
    std::env::var("COLUMNS")
        .ok()
        .and_then(|width| width.parse().ok())
        .filter(|&n| n > 0)
        .unwrap_or(80)
}

pub fn details(task: &TaskDetails) -> String {
    let card = &task.card;
    let fields = [
        ("ID", card.id.as_str()),
        ("Path", &card.path),
        ("Title", &card.title),
        ("Status", &card.status),
        ("Priority", card.priority.as_deref().unwrap_or("-")),
        ("Assignees", &list(&card.assignees)),
        ("Tags", &list(&card.tags)),
        ("Due", card.due.as_deref().unwrap_or("-")),
        ("Rank", card.rank.as_deref().unwrap_or("-")),
        ("Created", &task.created),
        ("Updated", task.updated.as_deref().unwrap_or("-")),
        ("Version", &task.version),
    ];
    let mut text = fields
        .map(|(key, value)| format!("{key}: {}", single_line(value)))
        .join("\n");
    if !task.body.is_empty() {
        text.push_str("\n\n");
        let body = task.body.strip_suffix('\n').unwrap_or(&task.body);
        if io::stdout().is_terminal() {
            for c in body.chars() {
                if c.is_control() && !matches!(c, '\n' | '\t') {
                    text.extend(c.escape_default());
                } else {
                    text.push(c);
                }
            }
        } else {
            text.push_str(body);
        }
    }
    text
}

pub fn edit_summary(current: &TaskDetails, updated: &TaskDetails) -> String {
    let (a, b) = (&current.card, &updated.card);
    let fields = [
        (a.title != b.title, "title"),
        (a.status != b.status, "status"),
        (a.priority != b.priority, "priority"),
        (a.assignees != b.assignees, "assignees"),
        (a.tags != b.tags, "tags"),
        (a.due != b.due, "due"),
        (current.body != updated.body, "body"),
    ];
    let changed: Vec<_> = fields
        .into_iter()
        .filter_map(|(changed, name)| changed.then_some(name))
        .collect();
    let id = single_line(&b.id);
    if changed.is_empty() {
        let message = if current.version == updated.version {
            "no changes"
        } else {
            "updated task file"
        };
        format!("{id}: {message}")
    } else {
        format!("{id}: updated {}", changed.join(", "))
    }
}

fn list(values: &[String]) -> String {
    if values.is_empty() {
        "-".into()
    } else {
        values.join(", ")
    }
}

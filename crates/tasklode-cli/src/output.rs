mod columns;

use std::fmt::Display;
use std::io::{self, IsTerminal, Write};

use columns::{display_width, truncate};
use serde_json::{Value, json};
use tasklode_core::{Card, TaskDetails, WriteError};

pub fn emit(output: impl Display) -> Result<(), WriteError> {
    writeln!(io::stdout().lock(), "{output}").map_err(|e| WriteError::File(format!("stdout: {e}")))
}

pub fn report_error(json: bool, code: &str, message: &str) {
    if json {
        eprintln!("{}", json!({"error": {"code": code, "message": message}}));
        return;
    }
    text_error(message);
}

pub fn text_error(message: &str) {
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

pub fn task_json(board: &str, mut task: Value) -> Value {
    task["board"] = json!(board);
    task
}

pub fn task_message(board: &str, id: &str, title: &str, message: &str) -> String {
    let title = truncate(single_line(title), 60);
    single_line(&format!("{id} [{board}] {}: {message}", json!(title)))
}

pub fn table(cards: &[Card]) -> String {
    let mut rows = vec![
        vec!["ID", "STATUS", "PRIORITY", "ASSIGNEES", "TITLE"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
    ];
    rows.extend(cards.iter().map(|card| {
        vec![
            single_line(&card.id),
            single_line(&card.status),
            single_line(card.priority.as_deref().unwrap_or("-")),
            single_line(&list(&card.assignees)),
            single_line(&card.title),
        ]
    }));
    render_table(rows, Some(4))
}

pub fn parse_fields(value: &str, details: bool) -> Result<Vec<&str>, WriteError> {
    let card = [
        "id",
        "path",
        "title",
        "status",
        "area",
        "priority",
        "assignees",
        "tags",
        "due",
        "start",
        "scheduled_moves",
        "rank",
        "blocked_by",
        "blocks",
        "next_steps",
        "previous_steps",
        "ready",
        "updated",
        "updated_by",
        "version",
    ];
    let detail = ["board", "created", "body", "notes"];
    let mut fields = Vec::new();
    for field in value.split(',').map(str::trim) {
        if !(card.contains(&field) || details && detail.contains(&field)) {
            return Err(WriteError::Invalid(format!(
                "unknown output field `{field}`"
            )));
        }
        if fields.contains(&field) {
            return Err(WriteError::Invalid(format!(
                "output field `{field}` is repeated"
            )));
        }
        fields.push(field);
    }
    Ok(fields)
}

pub fn project(source: &Value, fields: &[&str]) -> Value {
    Value::Object(
        fields
            .iter()
            .map(|&field| (field.into(), source[field].clone()))
            .collect(),
    )
}

pub fn projected_table(rows: &[Value], fields: &[&str]) -> String {
    let mut table = vec![fields.iter().map(|field| field.to_uppercase()).collect()];
    table.extend(rows.iter().map(|row| {
        fields
            .iter()
            .map(|field| single_line(&value_text(&row[field])))
            .collect()
    }));
    render_table(table, fields.iter().position(|&field| field == "title"))
}

fn value_text(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        Value::Null => "-".into(),
        Value::Array(values) if !values.is_empty() => {
            values.iter().map(value_text).collect::<Vec<_>>().join(", ")
        }
        Value::Array(_) => "-".into(),
        value => value.to_string(),
    }
}

fn render_table(rows: Vec<Vec<String>>, title: Option<usize>) -> String {
    let mut widths: Vec<_> = (0..rows[0].len())
        .map(|i| {
            rows.iter()
                .map(|row| display_width(&row[i]))
                .max()
                .unwrap_or(0)
        })
        .collect();
    if let Some(title) = title {
        let limit = if io::stdout().is_terminal() {
            let other_widths = widths.iter().sum::<usize>() - widths[title];
            terminal_width().saturating_sub(other_widths + 2 * (widths.len() - 1))
        } else {
            60
        };
        widths[title] = widths[title].min(limit);
    }
    rows.into_iter()
        .map(|row| {
            let last = row.len() - 1;
            row.into_iter()
                .enumerate()
                .map(|(i, mut value)| {
                    if Some(i) == title {
                        value = truncate(value, widths[i]);
                    }
                    if i != last {
                        let padding = widths[i] - display_width(&value);
                        value.extend(std::iter::repeat_n(' ', padding));
                    }
                    value
                })
                .collect::<Vec<_>>()
                .join("  ")
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn show(
    board: &str,
    task: &TaskDetails,
    json: bool,
    fields: Option<&[&str]>,
    body_only: bool,
) -> Result<(), WriteError> {
    if body_only {
        return if json {
            emit(json!(task.body))
        } else {
            io::stdout()
                .lock()
                .write_all(terminal_body(&task.body).as_bytes())
                .map_err(|e| WriteError::File(format!("stdout: {e}")))
        };
    }
    if let Some(fields) = fields {
        let selected = project(&task_json(board, json!(task)), fields);
        return if json {
            emit(selected)
        } else {
            emit(
                fields
                    .iter()
                    .map(|&field| {
                        let value = if field == "body" {
                            terminal_body(&task.body)
                        } else {
                            single_line(&value_text(&selected[field]))
                        };
                        format!("{field}: {value}")
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        };
    }
    if json {
        emit(task_json(board, json!(task)))
    } else {
        emit(details(board, task))
    }
}

fn terminal_body(body: &str) -> String {
    if !io::stdout().is_terminal() {
        return body.to_owned();
    }
    let mut text = String::new();
    for c in body.chars() {
        if c.is_control() && !matches!(c, '\n' | '\t') {
            text.extend(c.escape_default());
        } else {
            text.push(c);
        }
    }
    text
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

fn details(board: &str, task: &TaskDetails) -> String {
    let card = &task.card;
    let fields = [
        ("ID", card.id.as_str()),
        ("Board", board),
        ("Path", &card.path),
        ("Title", &card.title),
        ("Status", &card.status),
        ("Area", card.area.as_deref().unwrap_or("-")),
        ("Priority", card.priority.as_deref().unwrap_or("-")),
        ("Assignees", &list(&card.assignees)),
        ("Tags", &list(&card.tags)),
        ("Due", card.due.as_deref().unwrap_or("-")),
        ("Rank", card.rank.as_deref().unwrap_or("-")),
        ("Waiting for", &list(&card.blocked_by)),
        ("Blocks", &list(&card.blocks)),
        ("Next steps", &list(&card.next_steps)),
        ("Previous steps", &list(&card.previous_steps)),
        ("Ready", if card.ready { "yes" } else { "no" }),
        ("Created", &task.created),
        ("Updated", card.updated.as_deref().unwrap_or("-")),
        ("Version", &task.card.version),
    ];
    let mut text = fields
        .map(|(key, value)| format!("{key}: {}", single_line(value)))
        .join("\n");
    if let Some(start) = &card.start {
        text.push_str(&format!("\nStart: {}", single_line(start)));
    }
    for m in &card.scheduled_moves {
        text.push_str(&format!(
            "\nScheduled: {}  {} -> {}",
            single_line(&m.at),
            single_line(m.from.as_deref().unwrap_or("*")),
            single_line(&m.to)
        ));
    }
    if let Some(actor) = &card.updated_by {
        text.push_str(&format!("\nUpdated by: {}", single_line(actor)));
    }
    if !task.body.is_empty() {
        text.push_str("\n\n");
        let body = task.body.strip_suffix('\n').unwrap_or(&task.body);
        text.push_str(&terminal_body(body));
    }
    text
}

pub fn edit_summary(board: &str, current: &TaskDetails, updated: &TaskDetails) -> String {
    let (a, b) = (&current.card, &updated.card);
    let fields = [
        (a.title != b.title, "title"),
        (a.status != b.status, "status"),
        (a.area != b.area, "area"),
        (a.priority != b.priority, "priority"),
        (a.assignees != b.assignees, "assignees"),
        (a.tags != b.tags, "tags"),
        (a.due != b.due, "due"),
        (a.start != b.start, "start"),
        (a.scheduled_moves != b.scheduled_moves, "scheduled_moves"),
        (current.body != updated.body, "body"),
    ];
    let changed: Vec<_> = fields
        .into_iter()
        .filter_map(|(changed, name)| changed.then_some(name))
        .collect();
    let message = if !changed.is_empty() {
        format!("updated {}", changed.join(", "))
    } else if a.version == b.version {
        "no changes".into()
    } else {
        "updated task file".into()
    };
    task_message(board, &b.id, &b.title, &message)
}

fn list(values: &[String]) -> String {
    if values.is_empty() {
        "-".into()
    } else {
        values.join(", ")
    }
}

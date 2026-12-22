//! Translate task lists to ordinary task creation requests.

mod backlog;
mod github;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;

use saphyr::{
    LoadableYamlNode, Mapping, MarkedYaml, SafelyIndex, Scalar, Yaml, YamlData, YamlEmitter,
};
use serde::{Deserialize, Serialize};

use crate::board::{Config, Status, load_users, scalar};
use crate::settings::{
    CONFIG, checked_path, render_string_list, valid_area_name, write_if_unchanged,
};
use crate::tasks::{TITLE_MAX, lock_task_ids, validate_due};
use crate::{Created, NewTask, TaskFile, WriteError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ImportFormat {
    Gfm,
    Csv,
    TodoTxt,
    Yaml,
    Github,
    #[serde(rename = "backlog-md")]
    BacklogMd,
}

#[derive(Default, Serialize)]
pub struct ImportReport {
    pub dry_run: bool,
    pub columns: BTreeMap<String, usize>,
    pub created: Vec<Created>,
    pub unknown_columns: Vec<String>,
    #[serde(skip)]
    pub header_line: usize,
    pub areas: BTreeSet<String>,
    pub warnings: Vec<ImportIssue>,
    pub skipped: Vec<ImportIssue>,
    pub problems: Vec<ImportIssue>,
}

#[derive(Serialize)]
pub struct ImportIssue {
    pub line: usize,
    pub reason: String,
}

type Item<T = NewTask> = (usize, Result<T, String>);

#[derive(Default)]
pub(crate) struct Row {
    pub task: NewTask,
    pub created: Option<String>,
    source_id: Option<String>,
    pub dependencies: Vec<String>,
    pub blocked_by: Vec<String>,
}

/// Source IDs are scoped to one input and ambiguous IDs never resolve.
#[derive(Default)]
pub(crate) struct ImportIds(HashMap<String, Option<String>>);

impl ImportIds {
    pub fn record(&mut self, row: &Row, id: &str) {
        if let Some(source) = &row.source_id {
            self.0
                .entry(source.to_ascii_lowercase())
                .and_modify(|target| *target = None)
                .or_insert_with(|| Some(id.to_owned()));
        }
    }

    pub fn resolve(&self, row: &mut Row, own: &str) {
        row.dependencies.retain(|dependency| {
            if let Some(Some(id)) = self.0.get(&dependency.to_ascii_lowercase())
                && id != own
            {
                push_unique(&mut row.blocked_by, id);
                false
            } else {
                true
            }
        });
    }
}

struct Adapter<'a> {
    root: Option<&'a Path>,
    status: Option<&'a str>,
    open: &'a str,
    done: Option<&'a str>,
    statuses: &'a [Status],
    areas: &'a [String],
    priorities: &'a [String],
}

impl Adapter<'_> {
    fn column(&self, complete: bool) -> Result<String, String> {
        self.status
            .or(if complete { self.done } else { Some(self.open) })
            .map(str::to_owned)
            .ok_or_else(|| "no done column is configured (use --status)".to_owned())
    }

    fn members(&self) -> HashSet<String> {
        self.root
            .map(|root| load_users(root).0.into_iter().map(|user| user.id).collect())
            .unwrap_or_default()
    }

    fn external_status(&self, state: &str) -> Result<String, String> {
        if self.status.is_some() {
            return self.column(false);
        }
        let state = state.trim().to_ascii_lowercase();
        let column = match state.as_str() {
            "done" | "closed" => return self.column(true),
            "in progress" | "in-progress" => self.statuses.iter().find(|s| s.is_in_progress()),
            "review" | "in review" => self.statuses.iter().find(|s| s.is_review()),
            _ => None,
        };
        Ok(column.map_or(self.open, |s| &s.id).to_owned())
    }
}

fn assignees(
    logins: impl Iterator<Item = String>,
    members: &HashSet<String>,
    line: usize,
    report: &mut ImportReport,
) -> Vec<String> {
    let mut ids = Vec::new();
    for login in logins {
        let id = format!("@{}", login.trim().trim_start_matches('@'));
        if members.contains(&id) {
            push_unique(&mut ids, &id);
        } else {
            report
                .warnings
                .push(issue(line, &format!("unknown assignee {id}")));
        }
    }
    ids
}

fn created(value: Option<&str>) -> Result<Option<String>, String> {
    value
        .map(|s| {
            s.get(..10)
                .filter(|date| crate::tasks::is_date(date))
                .map(str::to_owned)
                .ok_or_else(|| "invalid creation date".to_owned())
        })
        .transpose()
}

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
        if !dry_run {
            self.check_unlocked(self.board(board)?)?;
        }
        let text = format.read_source(source)?;
        let (mut report, tasks) = self.preview_import(root, board, &text, format, status, None)?;
        report.dry_run = dry_run;
        if dry_run || tasks.is_empty() {
            return Ok(report);
        }

        let _lock = lock_task_ids(root)?;
        let options = self.board_options(board)?;
        let mut config = self.clone();
        if report
            .areas
            .iter()
            .any(|area| !options.areas.contains(area))
        {
            let path = checked_path(root, Path::new(CONFIG))?;
            if !fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()) {
                return Err(WriteError::Conflict(path));
            }
            if fs::canonicalize(source).ok() == fs::canonicalize(&path).ok() {
                return Err(WriteError::Refused(
                    "the import source is the board config; use a separate source file".into(),
                ));
            }
            let text = fs::read_to_string(&path)
                .map_err(|error| crate::settings::settings_error(&path, &error))?;
            if crate::fingerprint::version(text.as_bytes()) != self.config_version {
                return Err(WriteError::Conflict(path));
            }
            let updated = config.import_areas(&path, &text, Some(board), &report.areas)?;
            config = crate::settings::parse_settings(root, &path, &updated)?
                .with_actor(root, self.actor.as_deref())?;
            write_if_unchanged(&path, &text, &updated)?;
        }
        report.columns.clear();
        let mut highest = config.task_numbers(root).0;
        let mut ids = ImportIds::default();
        let mut pending = Vec::new();
        for (line, row) in tasks {
            match config.create_imported_task(root, board, &row, &mut highest) {
                Ok((created, text)) => {
                    ids.record(&row, &created.id);
                    *report.columns.entry(row.task.status.clone()).or_default() += 1;
                    if !row.dependencies.is_empty() {
                        pending.push((line, report.created.len(), row, text));
                    }
                    report.created.push(created);
                }
                Err(error) => report.problems.push(issue(line, &error.to_string())),
            }
        }
        // Keep original dependencies in the body until their targets have actually
        // been written. A failed write must never point at a future, unrelated task.
        for (line, index, mut row, original) in pending {
            let created = &report.created[index];
            ids.resolve(&mut row, &created.id);
            if row.blocked_by.is_empty() {
                continue;
            }
            let result = config
                .render_imported_task(root, config.board_options(board)?, &row, &created.id)
                .and_then(|(_, text)| {
                    write_if_unchanged(&root.join(&created.path), &original, &text)
                });
            if let Err(error) = result {
                report.problems.push(issue(line, &error.to_string()));
            }
        }
        Ok(report)
    }

    pub(crate) fn import_areas(
        &self,
        config_path: &Path,
        text: &str,
        board: Option<&str>,
        areas: &BTreeSet<String>,
    ) -> Result<String, WriteError> {
        if areas.is_empty() {
            return Ok(text.into());
        }
        let scope = self.setting_scope(board, "areas")?;
        let mut current = self.options_for_scope(scope).areas.clone();
        let added: Vec<_> = areas
            .difference(&current.iter().cloned().collect())
            .cloned()
            .collect();
        if added.is_empty() {
            return Ok(text.into());
        }
        current.extend(added);
        crate::board_settings::replace_scoped_setting(
            config_path,
            text,
            scope,
            "areas",
            Some(&render_string_list(&current)),
        )
    }

    pub(crate) fn preview_import(
        &self,
        root: &Path,
        board: &str,
        source: &str,
        format: ImportFormat,
        status: Option<&str>,
        area: Option<&str>,
    ) -> Result<(ImportReport, Vec<(usize, Row)>), WriteError> {
        let board = self.board(board)?;
        let options = self.effective(board);
        if let Some(status) = status {
            options.validate_status(status)?;
        }
        let source = source.trim_start_matches('\u{feff}');
        let mut report = ImportReport {
            dry_run: true,
            ..Default::default()
        };
        let open = options.first_status()?;
        let done = options
            .statuses
            .iter()
            .find(|column| options.done_statuses.contains(&column.id));
        let adapter = Adapter {
            root: Some(root),
            status,
            open,
            done: done.map(|column| column.id.as_str()),
            statuses: &options.statuses,
            priorities: &options.priorities,
            areas: &options.areas,
        };
        let items = format.parse(source, &adapter, &mut report);

        let mut existing = HashMap::<_, Vec<_>>::new();
        for card in self.read_board(root, board).0 {
            existing
                .entry(card.title.trim().to_owned())
                .or_default()
                .push(card.path);
        }
        let mut titles = HashSet::new();
        let preview_id = format!("{}-1", self.id_prefix);
        let mut validation = options.clone();
        let mut tasks = Vec::new();
        for (line, item) in items {
            let result = item.map_err(WriteError::Invalid).and_then(|mut row| {
                let task = &mut row.task;
                let title = task.title.trim().to_owned();
                let original = task.title.clone();
                let shortened = shorten_title(task);
                if titles.contains(&title)
                    || existing.contains_key(&title)
                    || shortened
                        && existing.get(&task.title).is_some_and(|paths| {
                            paths
                                .iter()
                                .any(|path| has_full_title(root, path, &original))
                        })
                {
                    report.skipped.push(issue(
                        line,
                        "title already exists on the board or in the source",
                    ));
                    return Ok(());
                }
                if shortened {
                    report
                        .warnings
                        .push(issue(line, "shortened title; full text kept in the body"));
                }
                if let Some(area) = area {
                    task.area = Some(area.into());
                }
                if (area.is_some() || matches!(format, ImportFormat::Csv | ImportFormat::Yaml))
                    && let Some(area) = &mut task.area
                {
                    let normalized = area.trim().to_lowercase();
                    valid_area_name(&normalized)?;
                    *area = validation
                        .areas
                        .iter()
                        .find(|area| **area == normalized)
                        .or_else(|| {
                            validation
                                .areas
                                .iter()
                                .find(|area| area.to_lowercase() == normalized)
                        })
                        .cloned()
                        .unwrap_or(normalized);
                    if !validation.areas.contains(area) {
                        validation.areas.push(area.clone());
                    }
                }

                self.render_imported_task(root, &validation, &row, &preview_id)?;
                let task = &row.task;
                if let Some(area) = &task.area {
                    report.areas.insert(area.clone());
                }
                titles.insert(title);
                *report.columns.entry(task.status.clone()).or_default() += 1;
                tasks.push((line, row));
                Ok(())
            });
            if let Err(error @ WriteError::Refused(_)) = result {
                return Err(error);
            }
            if let Err(reason) = result {
                report.problems.push(issue(line, &reason.to_string()));
            }
        }
        Ok((report, tasks))
    }
}

fn issue(line: usize, reason: &str) -> ImportIssue {
    ImportIssue {
        line,
        reason: reason.chars().take(80).collect(),
    }
}

fn has_full_title(root: &Path, path: &str, title: &str) -> bool {
    fs::read_to_string(root.join(path)).is_ok_and(|text| {
        TaskFile::parse(&text).is_ok_and(|file| {
            file.body()
                .strip_prefix(title)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with("\n\n"))
        })
    })
}

fn shorten_title(task: &mut NewTask) -> bool {
    let title = task.title.trim();
    if title.is_empty()
        || !task.title.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
            && title.chars().count() <= TITLE_MAX
    {
        return false;
    }
    let flat = task.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut prefix = flat.as_str();
    if let Some((cut, next)) = flat.char_indices().nth(TITLE_MAX - 1) {
        prefix = &flat[..cut];
        if next != ' '
            && !prefix.ends_with(' ')
            && let Some((word, _)) = prefix.rsplit_once(' ')
        {
            prefix = word;
        }
    }
    let title = format!("{}…", prefix.trim_end());
    let original = std::mem::replace(&mut task.title, title);
    let body = task.body.take().unwrap_or_default();
    task.body = Some(if body.is_empty() {
        original
    } else {
        format!("{original}\n\n{body}")
    });
    true
}

impl ImportFormat {
    pub const ALL: [(&'static str, Self); 6] = [
        ("gfm", Self::Gfm),
        ("csv", Self::Csv),
        ("yaml", Self::Yaml),
        ("todotxt", Self::TodoTxt),
        ("github", Self::Github),
        ("backlog-md", Self::BacklogMd),
    ];

    pub fn read_source(self, path: &Path) -> Result<String, WriteError> {
        if self == Self::BacklogMd {
            return backlog::read(path);
        }
        fs::read_to_string(path).map_err(|error| crate::settings::settings_error(path, &error))
    }

    fn parse(self, source: &str, ctx: &Adapter<'_>, report: &mut ImportReport) -> Vec<Item<Row>> {
        let column = |complete| ctx.column(complete);
        let items = match self {
            Self::Github => return github::parse(source, ctx, report),
            Self::BacklogMd => return backlog::parse(source, ctx, report),
            Self::Gfm => {
                let members = ctx.members();
                gfm(
                    source,
                    ctx.areas,
                    &members.iter().map(String::as_str).collect(),
                    column,
                )
            }
            Self::Csv => {
                report.header_line = source
                    .lines()
                    .position(|line| !line.trim().is_empty())
                    .unwrap_or_default()
                    + 1;
                let mut items = csv(source, &mut report.unknown_columns);
                for task in items.iter_mut().filter_map(|(_, item)| item.as_mut().ok()) {
                    if let Some(status) = ctx.status {
                        task.status = status.into();
                    } else if task.status.is_empty() {
                        task.status = ctx.open.into();
                    }
                }
                items
            }
            Self::Yaml => yaml(source, |entry| {
                yaml_task(entry, ctx.status, ctx.statuses, ctx.priorities, &column)
            }),
            Self::TodoTxt => source
                .lines()
                .enumerate()
                .filter(|(_, line)| todo_line(line))
                .map(|(i, line)| (i + 1, todo_txt(line, ctx.priorities, &column)))
                .collect(),
        };
        items
            .into_iter()
            .map(|(line, item)| {
                (
                    line,
                    item.map(|task| Row {
                        task,
                        ..Default::default()
                    }),
                )
            })
            .collect()
    }

    /// Count recognizable entries for candidate detection, using the import parsers.
    pub fn entries(self, source: &str) -> usize {
        let source = source.trim_start_matches('\u{feff}');
        let ctx = Adapter {
            root: None,
            status: None,
            open: "todo",
            done: Some("todo"),
            statuses: &[],
            priorities: &[],
            areas: &[],
        };
        let items = self.parse(source, &ctx, &mut ImportReport::default());
        items
            .into_iter()
            .filter(|(_, item)| {
                item.as_ref()
                    .is_ok_and(|row| !row.task.title.trim().is_empty())
            })
            .count()
    }
}

fn yaml(source: &str, task: impl Fn(Yaml<'_>) -> Result<NewTask, String>) -> Vec<Item> {
    let docs = match MarkedYaml::load_from_str(source) {
        Ok(docs) => docs,
        Err(error) => return vec![(error.marker().line(), Err("invalid YAML".into()))],
    };
    let [doc] = docs.as_slice() else {
        return vec![(1, Err("expected one YAML document with a task list".into()))];
    };
    let entries = doc.data.as_vec().or_else(|| {
        ["items", "tasks", "todos", "entries"]
            .into_iter()
            .find_map(|key| doc.get(key).and_then(|node| node.data.as_vec()))
    });
    let Some(entries) = entries else {
        return vec![(
            1,
            Err("expected a YAML task list (items, tasks, todos or entries)".into()),
        )];
    };
    entries
        .iter()
        .map(|entry| (entry.span.start.line(), task(unmark(entry))))
        .collect()
}

fn unmark<'a>(node: &MarkedYaml<'a>) -> Yaml<'a> {
    match &node.data {
        YamlData::Value(value) => Yaml::Value(value.clone()),
        YamlData::Sequence(items) => Yaml::Sequence(items.iter().map(unmark).collect()),
        YamlData::Mapping(fields) => {
            Yaml::Mapping(fields.iter().map(|(k, v)| (unmark(k), unmark(v))).collect())
        }
        YamlData::Tagged(tag, value) => Yaml::Tagged(tag.clone(), Box::new(unmark(value))),
        YamlData::Representation(value, style, tag) => {
            Yaml::Representation(value.clone(), *style, tag.clone())
        }
        YamlData::Alias(id) => Yaml::Alias(*id),
        YamlData::BadValue => Yaml::BadValue,
    }
}

fn yaml_task(
    entry: Yaml<'_>,
    override_status: Option<&str>,
    statuses: &[Status],
    priorities: &[String],
    column: &impl Fn(bool) -> Result<String, String>,
) -> Result<NewTask, String> {
    let Yaml::Mapping(mut fields) = entry else {
        return Err("expected a YAML mapping with a title".into());
    };
    let title = take_text(&mut fields, &["title", "name", "summary"], Some)
        .ok_or("expected a title, name or summary")?;
    let status = take_text(&mut fields, &["status", "state"], |value| {
        let value = value.trim().to_lowercase();
        (matches!(
            value.as_str(),
            "done" | "closed" | "completed" | "todo" | "open" | "pending"
        ) || statuses.iter().any(|status| status.id == value))
        .then_some(value)
    })
    .unwrap_or_default();
    let status = match (override_status, status.as_str()) {
        (Some(status), _) => status.to_owned(),
        (_, "done" | "closed" | "completed") => column(true)?,
        (_, status) if statuses.iter().any(|column| column.id == status) => status.to_owned(),
        _ => column(false)?,
    };
    let priority = take_text(&mut fields, &["priority"], |value| {
        let value = value.trim().to_lowercase();
        (priorities.is_empty() || priorities.contains(&value)).then_some(value)
    });
    let mut area = take_text(&mut fields, &["area", "category", "project"], |value| {
        valid_area_name(&value.trim().to_lowercase())
            .is_ok()
            .then_some(value)
    });
    let label_area = take_text(&mut fields, &["labels"], |value| {
        valid_area_name(&value.trim().to_lowercase())
            .is_ok()
            .then_some(value)
    });
    area = area.or(label_area);
    let due = take_text(&mut fields, &["due", "deadline"], |value| {
        let value = value.trim();
        validate_due(value).is_ok().then(|| value.to_owned())
    });
    let mut body =
        take_text(&mut fields, &["notes", "description", "body"], Some).unwrap_or_default();
    let docs = take_text(&mut fields, &["path", "link", "url"], Some);
    let mut tags = Vec::new();
    if let Some(labels) = fields
        .get(&crate::edit::yaml_key("labels"))
        .and_then(Yaml::as_vec)
        && let Some(values) = labels.iter().map(scalar).collect::<Option<Vec<_>>>()
    {
        for label in &values {
            let label = label.trim().to_lowercase();
            if valid_area_name(&label).is_ok() {
                push_unique(&mut tags, &label);
            }
        }
        if area.is_none() {
            area = tags.first().cloned();
        }
        if !tags.is_empty() {
            fields.remove(&crate::edit::yaml_key("labels"));
        }
    }
    if let Some(docs) = docs {
        append_body(&mut body, &format!("Docs: {docs}"));
    }
    let mut extra = Vec::new();
    for (key, value) in fields {
        if matches!(value, Yaml::Value(Scalar::Null))
            || value.as_vec().is_some_and(Vec::is_empty)
            || value.as_mapping().is_some_and(Mapping::is_empty)
            || value.as_str().is_some_and(|text| text.trim().is_empty())
        {
            continue;
        }
        let mut yaml = String::new();
        YamlEmitter::new(&mut yaml)
            .dump(&Yaml::Mapping([(key, value)].into_iter().collect()))
            .map_err(|_| "could not preserve unmapped YAML fields")?;
        extra.push(yaml.strip_prefix("---\n").unwrap_or(&yaml).to_owned());
    }
    append_imported(&mut body, &extra);
    Ok(NewTask {
        title,
        status,
        priority,
        area,
        tags,
        due,
        body: (!body.is_empty()).then_some(body),
        ..Default::default()
    })
}

fn take_text(
    fields: &mut Mapping<'_>,
    keys: &[&'static str],
    parse: impl Fn(String) -> Option<String>,
) -> Option<String> {
    let value = keys.iter().find_map(|key| {
        let key = crate::edit::yaml_key(key);
        let value = fields.get(&key).and_then(scalar)?;
        if value.trim().is_empty() {
            return None;
        }
        parse(value)
    });
    if value.is_some() {
        for key in keys {
            fields.remove(&crate::edit::yaml_key(key));
        }
    }
    value
}

fn append_imported(body: &mut String, fields: &[String]) {
    let (separator, end) = match fields.len() {
        0 => return,
        1 => (" ", " "),
        _ => ("\n", "\n"),
    };
    let fields = fields
        .iter()
        .map(|field| {
            field
                .replace('\\', "\\\\")
                .replace('\r', "\\r")
                .replace('\n', "\\n")
                .replace("-->", "--&gt;")
                .replace("--!>", "--!&gt;")
        })
        .collect::<Vec<_>>()
        .join("\n");
    append_body(body, &format!("<!-- imported:{separator}{fields}{end}-->"));
}

fn append_body(body: &mut String, text: &str) {
    if !body.is_empty() {
        body.push_str("\n\n");
    }
    body.push_str(text);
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
        let item = checklist_marker(text).and_then(|value| {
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

fn checklist_marker(line: &str) -> Option<&str> {
    let (marker, rest) = line.split_once(char::is_whitespace)?;
    let ordered = marker.strip_suffix(['.', ')']).is_some_and(|number| {
        (1..=9).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit())
    });
    (ordered || matches!(marker, "-" | "*" | "+"))
        .then(|| rest.trim_start().strip_prefix('['))
        .flatten()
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

fn todo_line(line: &str) -> bool {
    let line = line.trim();
    !line.is_empty() && !line.starts_with('#')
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
            .map(|key| key.chars().take(80).collect()),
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
                    let mut extra = Vec::new();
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
                            _ => extra.push(format!("{key}: {value}")),
                        }
                    }
                    if !extra.is_empty() {
                        append_imported(task.body.get_or_insert_with(String::new), &extra);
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
    fn adapter_names_match_the_board_import_api() {
        for (name, format) in ImportFormat::ALL {
            assert_eq!(serde_json::to_value(format).unwrap(), name);
        }
    }

    #[test]
    fn malformed_github_entries_do_not_hide_valid_issues() {
        let root = crate::tempdir::Dir::new();
        let source = r#"[{},{"number":12,"title":"Water mint","state":"OPEN","url":"https://example.org/12","createdAt":"2025-02-29"},{"number":13,"title":"Find pot","state":"OPEN","url":"https://example.org/13"}]"#;
        let plan = crate::Setup::plan(
            &root.0,
            Path::new("tasks"),
            crate::SetupSource::Collection(source, ImportFormat::Github),
        )
        .unwrap();
        let report = &plan.imports[0];
        assert_eq!(
            report.problems.iter().map(|p| p.line).collect::<Vec<_>>(),
            [1, 2]
        );
        assert_eq!(report.columns["todo"], 1);
    }

    #[cfg(unix)]
    #[test]
    fn backlog_rejects_symlinked_tasks_and_directories() {
        use std::os::unix::fs::symlink;
        let root = crate::tempdir::Dir::new();
        let dir = root.0.join("backlog");
        fs::create_dir(&dir).unwrap();
        symlink(&root.0, dir.join("tasks")).unwrap();
        assert!(ImportFormat::BacklogMd.read_source(&dir).is_err());
        symlink(dir.join("missing.md"), root.0.join("task-1.md")).unwrap();
        assert!(ImportFormat::BacklogMd.read_source(&root.0).is_err());
    }

    #[test]
    fn setup_collection_keeps_unmapped_values_in_the_task_body() {
        for (format, source) in [
            (
                ImportFormat::Yaml,
                "- title: Plant mint\n  body: Use a pot.\n  checkbox: true\n",
            ),
            (
                ImportFormat::Csv,
                "title,body,checkbox,empty\nPlant mint,Use a pot.,true,\n",
            ),
        ] {
            let root = crate::tempdir::Dir::new();
            crate::Setup::plan(
                &root.0,
                Path::new("tasks"),
                crate::SetupSource::Collection(source, format),
            )
            .unwrap()
            .apply(&root.0)
            .unwrap();
            let text = fs::read_to_string(root.0.join("tasks/TL-1-plant-mint.md")).unwrap();
            let task = TaskFile::parse(&text).unwrap();
            assert_eq!(
                task.body(),
                "Use a pot.\n\n<!-- imported: checkbox: true -->"
            );
        }
    }

    #[test]
    fn gfm_recognizes_unordered_and_ordered_checklists() {
        let source = "* [ ] Trim tall grass\n+ [X] Clean tools\n1. [ ] Fill watering can\n2) [x] Prepare garden beds\n";
        assert_eq!(ImportFormat::Gfm.entries(source), 4);
    }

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

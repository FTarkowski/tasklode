use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;

use crate::board::{BoardOptions, load_users, resolve_board_path, scalar, validate_assignee};
use crate::edit::{insert_fields, read_mapping, yaml_key};
use crate::settings::{quote, settings_error, write_if_unchanged};
use crate::tasks::{next_after, task_number, today};
use crate::{Config, Invalid, ParseError, TaskFile, WriteError};

#[derive(Default, Serialize)]
pub struct AdoptReport {
    pub dry_run: bool,
    pub changes: Vec<Adoption>,
    pub skipped: Vec<Invalid>,
    pub problems: Vec<Invalid>,
    #[serde(skip)]
    pub conflict: bool,
}

#[derive(Serialize)]
pub struct Adoption {
    pub path: String,
    /// Fields in insertion order, with their values as plain text.
    pub added: Vec<(String, String)>,
}

struct Candidate {
    relative: PathBuf,
    text: String,
    file: TaskFile,
}

impl Config {
    pub fn adopt(
        &self,
        root: &Path,
        folder: &Path,
        status: Option<&str>,
        dry_run: bool,
    ) -> Result<AdoptReport, WriteError> {
        let normalized = crate::portable_path(folder)?;
        let folder = Path::new(&normalized);
        let target = resolve_board_path(root, "adopt", folder).map_err(WriteError::Invalid)?;
        let board = self
            .boards
            .iter()
            .find(|board| {
                resolve_board_path(root, &board.id, &board.path).as_ref() == Ok(&target)
            })
            .ok_or_else(|| {
                WriteError::Invalid(format!(
                    "`{}` is not a configured board folder. Add it in Settings → Board → Boards or under `boards` in .tasklode/config.yml.",
                    folder.display()
                ))
            })?;

        if !dry_run {
            self.check_unlocked(board)?;
        }
        self.adopt_notes(
            root,
            &board.path,
            (self.effective(board), status),
            dry_run,
            None,
            |relative, old, updated| {
                if dry_run {
                    Ok(())
                } else {
                    let path = target.join(relative.file_name().unwrap());
                    self.check_task_write(root, &path)?;
                    write_if_unchanged(&path, old, updated)
                }
            },
        )
    }

    pub(crate) fn adopt_notes(
        &self,
        root: &Path,
        folder: &Path,
        destination: (&BoardOptions, Option<&str>),
        dry_run: bool,
        selected_files: Option<&HashSet<PathBuf>>,
        mut save: impl FnMut(&Path, &str, &str) -> Result<(), WriteError>,
    ) -> Result<AdoptReport, WriteError> {
        let target = resolve_board_path(root, "adopt", folder).map_err(WriteError::Invalid)?;

        let (options, status) = destination;
        let status = match status {
            Some(status) => status,
            None => options.first_status()?,
        };
        options.validate_status(status)?;
        let (users, users_error) = load_users(root);
        if let Some(problem) = users_error {
            return Err(WriteError::File(format!(
                "{}: {}",
                problem.path, problem.error
            )));
        }

        let mut report = AdoptReport {
            dry_run,
            ..AdoptReport::default()
        };
        let mut entries = match fs::read_dir(&target) {
            Ok(entries) => entries
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| settings_error(&target, &error))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(report),
            Err(error) => return Err(settings_error(&target, &error)),
        };
        entries.sort_by_key(|entry| entry.file_name());
        let (mut highest, reserved) = self.task_numbers(root);
        let mut ids: HashMap<String, HashSet<PathBuf>> = HashMap::new();
        for (id, path) in reserved {
            let path = root.join(path);
            ids.entry(id)
                .or_default()
                .insert(path.canonicalize().unwrap_or(path));
        }

        // Read the eligible files before assigning numbers so an existing ID in a
        // later note also reserves its number.
        let mut candidates = Vec::new();
        for entry in entries {
            let relative = if folder == Path::new(".") {
                PathBuf::from(entry.file_name())
            } else {
                folder.join(entry.file_name())
            };
            if selected_files.is_some_and(|files| !files.contains(&relative)) {
                continue;
            }
            if relative.extension().is_none_or(|ext| ext != "md") {
                continue;
            }
            let path = relative
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/");
            let problem = |error| Invalid {
                path: path.clone(),
                error,
            };
            let candidate = (|| {
                let kind = entry.file_type().map_err(|e| e.to_string())?;
                if !kind.is_file() {
                    if kind.is_symlink() {
                        report.skipped.push(problem("symbolic link".into()));
                    }
                    return Ok(None);
                }
                if relative.to_str().is_none() {
                    return Err("file path is not UTF-8".into());
                }
                let text = fs::read_to_string(entry.path()).map_err(|e| e.to_string())?;
                let file = match TaskFile::parse(&text) {
                    Ok(file) => file,
                    Err(ParseError::MissingFrontmatter) => wrap_note(&text),
                    Err(error) => return Err(error.to_string()),
                };
                let yaml = read_mapping(file.frontmatter()).map_err(|e| e.to_string())?;
                if let Some(kind) = yaml.get(&yaml_key("type"))
                    && kind.as_str() != Some("task")
                {
                    report
                        .skipped
                        .push(problem("existing type is not task".into()));
                    return Ok(None);
                }
                if let Some(id) = yaml.get(&yaml_key("id")).and_then(scalar) {
                    if let Some(number) = task_number(&id) {
                        highest = highest.max(number);
                    }
                    ids.entry(id)
                        .or_default()
                        .insert(target.join(entry.file_name()));
                }
                drop(yaml);
                Ok(Some(Candidate {
                    relative,
                    text,
                    file,
                }))
            })();
            match candidate {
                Ok(Some(candidate)) => candidates.push(candidate),
                Ok(None) => {}
                Err(error) => report.problems.push(problem(error)),
            }
        }

        for Candidate {
            relative,
            text,
            mut file,
        } in candidates
        {
            let path = relative
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/");
            let result = (|| {
                let yaml = read_mapping(file.frontmatter())
                    .map_err(|error| WriteError::Invalid(error.to_string()))?;
                let mut added: Vec<(String, String)> = Vec::new();
                for (field, key) in [
                    ("type", "type"),
                    ("id", "id"),
                    ("title", self.fields.title.as_str()),
                    ("status", self.fields.status.as_str()),
                    ("created", self.fields.created.as_str()),
                ] {
                    if yaml.contains_key(&yaml_key(key)) {
                        continue;
                    }
                    let value = match field {
                        "type" => "task".into(),
                        "id" => format!("{}-{}", self.id_prefix, next_after(highest)?),
                        "title" => title(file.body(), &relative).into(),
                        "created" => first_commit_date(root, &relative).unwrap_or_else(today),
                        _ => status.into(),
                    };
                    added.push((key.to_owned(), value));
                }
                drop(yaml);
                if !added.is_empty() {
                    let fields: Vec<_> = added
                        .iter()
                        .map(|(key, value)| (quote(key), quote(value)))
                        .collect();
                    file.frontmatter = insert_fields(file.frontmatter(), &fields, file.eol())
                        .map_err(|error| WriteError::Invalid(error.to_string()))?;
                }
                let card = self
                    .card_from_file(path.clone(), &file)
                    .map_err(WriteError::Invalid)?;
                options.validate_status(&card.status)?;
                for user in &card.assignees {
                    validate_assignee(&users, user)?;
                }
                if let Some(priority) = &card.priority {
                    options.validate_priority(priority)?;
                }
                if added.is_empty() && selected_files.is_none() {
                    return Ok(None);
                }
                if ids.get(&card.id).is_some_and(|paths| paths.len() > 1) {
                    return Err(WriteError::Invalid(format!("duplicate ID {}", card.id)));
                }
                options.rules.check(
                    root,
                    self.actor.as_deref(),
                    None,
                    &card.status,
                    file.body(),
                )?;
                save(&relative, &text, &file.to_text())?;
                if added.is_empty() {
                    return Ok(None);
                }
                if added.iter().any(|(key, _)| key == "id") {
                    highest = next_after(highest)?;
                }
                Ok(Some(Adoption {
                    path: path.clone(),
                    added,
                }))
            })();
            match result {
                Ok(Some(change)) => report.changes.push(change),
                Ok(None) => {}
                Err(error @ WriteError::Refused(_)) => return Err(error),
                Err(error) => {
                    report.conflict |= matches!(error, WriteError::Conflict(_));
                    report.problems.push(Invalid {
                        path,
                        error: error.to_string(),
                    });
                }
            }
        }
        Ok(report)
    }
}

fn wrap_note(text: &str) -> TaskFile {
    let (bom, body) = text
        .strip_prefix('\u{feff}')
        .map_or(("", text), |body| ("\u{feff}", body));
    let eol = if body
        .split_inclusive('\n')
        .next()
        .is_some_and(|line| line.ends_with("\r\n"))
    {
        "\r\n"
    } else {
        "\n"
    };
    TaskFile {
        head: format!("{bom}---{eol}"),
        frontmatter: String::new(),
        close: format!("---{eol}"),
        body: body.into(),
    }
}

fn title<'a>(body: &'a str, path: &'a Path) -> &'a str {
    body.lines()
        .filter_map(|line| line.strip_prefix("# ").map(str::trim))
        .find(|heading| !heading.is_empty())
        .or_else(|| path.file_stem().and_then(|name| name.to_str()))
        .unwrap_or("Task")
}

fn first_commit_date(root: &Path, file: &Path) -> Option<String> {
    #[cfg(windows)]
    let file = file.to_str()?.replace('\\', "/");
    let output = Command::new("git")
        .current_dir(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env("GIT_NO_LAZY_FETCH", "1")
        .stdin(Stdio::null())
        .args([
            "--no-optional-locks",
            "--literal-pathspecs",
            "log",
            "--no-show-signature",
            "--no-notes",
            "--no-ext-diff",
            "--no-textconv",
            "--follow",
            "--diff-filter=A",
            "--format=%cs",
            "--",
        ])
        .arg(file)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    std::str::from_utf8(&output.stdout)
        .ok()?
        .lines()
        .last()
        .map(str::to_owned)
}

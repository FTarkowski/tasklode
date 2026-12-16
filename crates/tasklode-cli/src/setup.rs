use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use tasklode_core::{Config, ImportFormat, NewUser, Setup, SetupSource, UserKind, WriteError};

use crate::output::{emit, single_line};
use crate::{import_diagnostics, report_adoption, setup_ignore};

const KEYWORDS: &[&str] = &[
    "todo", "tasks", "backlog", "roadmap", "plan", "kanban", "issues",
];
const DAY: u64 = 86_400;
const RECENCY_POINTS: u32 = 14;

struct Candidate {
    path: PathBuf,
    format: Option<ImportFormat>,
    entries: usize,
    changed: Option<u64>,
}

pub fn run(
    root: &Path,
    explicit_root: bool,
    yes: bool,
    interactive: bool,
) -> Result<Option<String>, WriteError> {
    let root = root
        .canonicalize()
        .map_err(|error| file_error(root, &error))?;
    let has_git = git(&root)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .is_ok_and(|out| out.status.success() && out.stdout.starts_with(b"true"));
    let (mut candidates, notes) = detect(&root, has_git);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    candidates.sort_by_cached_key(|candidate| {
        (
            std::cmp::Reverse(score(candidate, now)),
            candidate.path.clone(),
        )
    });
    candidates.truncate(5);
    for (i, candidate) in candidates.iter().enumerate() {
        let age = candidate.changed.map_or(String::new(), |timestamp| {
            match now.saturating_sub(timestamp) / DAY {
                0 => ", changed today".into(),
                1 => ", changed 1 day ago".into(),
                days => format!(", changed {days} days ago"),
            }
        });
        let kind = match candidate.format {
            Some(ImportFormat::Gfm) => "Markdown checklist",
            Some(ImportFormat::Csv) => "CSV",
            Some(ImportFormat::TodoTxt) => "todo.txt",
            Some(ImportFormat::Yaml) => "YAML",
            None => "Markdown notes",
        };
        emit(format!(
            "  {}. {} — {} entries ({kind}){age}",
            i + 1,
            display(&candidate.path),
            candidate.entries
        ))?;
    }
    let other = candidates.len() + 1;
    let empty = other + 1;
    emit(format!("  {other}. Other path\n  {empty}. Empty board"))?;

    if !yes && !interactive {
        let action = if candidates.is_empty() {
            "create an empty board"
        } else {
            "accept the first candidate and setup defaults"
        };
        emit(format!(
            "Run {} to {action}.",
            setup_command("--yes", &root, explicit_root),
        ))?;
        return Err(WriteError::Refused(
            "setup needs a terminal or --yes".into(),
        ));
    }

    let default = if candidates.is_empty() { empty } else { 1 };
    let choice = if yes {
        default
    } else {
        let answer = ask(&format!("Choose a source [{default}] "))?;
        if answer.is_empty() {
            default
        } else {
            answer
                .parse()
                .ok()
                .filter(|n| (1..=empty).contains(n))
                .ok_or_else(|| WriteError::Invalid("choose a number from the list".into()))?
        }
    };
    let candidate = if choice == empty {
        None
    } else if choice == other {
        let input = ask("Repository file or folder ")?;
        let path = root.join(input);
        let canonical = path
            .canonicalize()
            .map_err(|error| file_error(&path, &error))?;
        let relative = canonical
            .strip_prefix(&root)
            .map_err(|_| WriteError::Invalid("choose a path inside the repository".into()))?;
        let path = if relative.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            relative.to_path_buf()
        };
        if path.starts_with(".tasklode") || path.starts_with(".git") {
            return Err(WriteError::Invalid(
                "choose a source outside repository metadata".into(),
            ));
        }
        if canonical.is_dir() {
            let entries = notes.get(&path).map_or(0, HashSet::len);
            if entries == 0 {
                return Err(WriteError::Invalid(
                    "no eligible Markdown notes in that folder".into(),
                ));
            }
            Some(Candidate {
                path,
                format: None,
                entries,
                changed: None,
            })
        } else {
            Some(collection(&root, &path, true).ok_or_else(|| WriteError::Invalid(
                "expected a YAML task list, Markdown checklist, CSV with a title column, or todo.txt".into(),
            ))?)
        }
    } else {
        Some(candidates.swap_remove(choice - 1))
    };

    let folder = destination(&root, candidate.as_ref())?;
    let source_text;
    let source = match &candidate {
        Some(Candidate {
            path,
            format: Some(format),
            ..
        }) => {
            source_text =
                fs::read_to_string(root.join(path)).map_err(|error| file_error(path, &error))?;
            SetupSource::Collection(&source_text, *format)
        }
        Some(Candidate { path, .. }) => SetupSource::Notes(path, &notes[path]),
        None => SetupSource::Empty,
    };
    let mut plan = Setup::plan(&root, &folder, source)?;
    let areas = if let Some(report) = &plan.import {
        import_diagnostics(report)?;
        if !report.areas.is_empty() {
            emit(single_line(&format!(
                "Areas: {}",
                report.areas.iter().cloned().collect::<Vec<_>>().join(", ")
            )))?;
        }
        report.areas.len()
    } else {
        0
    };
    if let Some(report) = &plan.adoption {
        let _ = report_adoption(report, false)?;
    }
    let count = plan.columns.values().sum::<usize>();
    if candidate.is_some() && count == 0 {
        return Err(WriteError::Invalid(
            "no task files can be created from the selected source".into(),
        ));
    }
    if has_git
        && git(&root)
            .args(["status", "--porcelain", "--ignore-submodules=all"])
            .output()
            .is_ok_and(|output| output.status.success() && !output.stdout.is_empty())
    {
        emit("Warning: the Git working tree has uncommitted changes.")?;
    }
    let mut counts = plan
        .columns
        .iter()
        .rev()
        .map(|(column, count)| format!("{count} {column}"))
        .collect::<Vec<_>>();
    counts.push(format!("{areas} areas"));
    let preserved = candidate.as_ref().map_or(String::new(), |source| {
        format!(" {} stays unchanged.", display(&source.path))
    });
    emit(single_line(&format!(
        "Create {}/ with {count} task files ({}).{preserved} Undo: {}.",
        display(&folder),
        counts.join(", "),
        setup_command("--undo", &root, explicit_root)
    )))?;
    if !yes
        && !matches!(
            ask("Continue? [y/N] ")?.to_ascii_lowercase().as_str(),
            "y" | "yes"
        )
    {
        emit("Setup cancelled.")?;
        return Ok(None);
    }
    if root.join(".tasklode/config.yml").is_file()
        && !Config::load(&root)
            .map_err(WriteError::File)?
            .renumber(&root, false)?
            .is_empty()
    {
        plan = Setup::plan(&root, &folder, source)?;
    }
    if interactive && !yes {
        let name = git_config(&root, "user.name");
        let email = git_config(&root, "user.email");
        let suggested = Setup::suggested_user_id(&name, &email);
        let users = choose_users(&suggested, ask)?;
        plan = plan.with_users(&root, &users)?;
    }
    let board = plan.board.clone();
    plan.apply(&root)?;
    Ok(Some(board))
}

fn git_config(root: &Path, key: &str) -> String {
    git(root)
        .args(["config", "--get", key])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map_or_else(String::new, |output| {
            String::from_utf8_lossy(&output.stdout).trim().into()
        })
}

fn choose_users(
    suggested: &str,
    mut ask: impl FnMut(&str) -> Result<String, WriteError>,
) -> Result<Vec<NewUser>, WriteError> {
    let person = ask(&format!(
        "Add people and agents: person ID ({suggested}; y to confirm, n for agents only, Enter to skip) "
    ))?;
    if person.is_empty() {
        return Ok(Vec::new());
    }
    let user = |id: &str, kind| NewUser {
        id: format!("@{}", id.trim_start_matches('@').to_ascii_lowercase()),
        name: None,
        email: None,
        kind,
        github: None,
        gitlab: None,
    };
    let mut users = Vec::new();
    if !person.eq_ignore_ascii_case("n") {
        let id = if person.eq_ignore_ascii_case("y") {
            suggested
        } else {
            &person
        };
        users.push(user(id, UserKind::Human));
    }
    loop {
        let agent = ask("Agent ID (1. @claude, 2. @codex, or custom ID; Enter to finish) ")?;
        let id = match agent.as_str() {
            "" => break,
            "1" => "@claude",
            "2" => "@codex",
            id => id,
        };
        let agent = user(id, UserKind::Agent);
        if users.iter().any(|entry| entry.id == agent.id) {
            emit("That ID is already selected.")?;
        } else {
            users.push(agent);
        }
    }
    Ok(users)
}

fn score(candidate: &Candidate, now: u64) -> (u32, u64) {
    let basename = candidate
        .path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let named = if KEYWORDS.contains(&basename.as_str()) {
        22
    } else if basename
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|part| KEYWORDS.contains(&part))
    {
        12
    } else {
        0
    };
    let content = if candidate.format.is_some() { 35 } else { 8 };
    let quantity = candidate.entries.checked_ilog2().unwrap_or(0).min(10) * 3;
    let freshness = candidate.changed.map_or(0, |changed| {
        RECENCY_POINTS - (now.saturating_sub(changed) / DAY).min(u64::from(RECENCY_POINTS)) as u32
    });
    (
        named + content + quantity + freshness,
        candidate.changed.unwrap_or_default(),
    )
}

type Notes = BTreeMap<PathBuf, HashSet<PathBuf>>;

fn detect(root: &Path, has_git: bool) -> (Vec<Candidate>, Notes) {
    let mut candidates = Vec::new();
    let mut notes = Notes::new();
    for path in setup_ignore::files(root) {
        let candidate = collection(root, &path, false);
        if path.extension().is_some_and(|ext| ext == "md") {
            let parent = path
                .parent()
                .filter(|path| !path.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            notes.entry(parent.into()).or_default().insert(path.clone());
        }
        candidates.extend(candidate);
    }
    candidates.extend(
        notes
            .iter()
            .filter(|(_, notes)| !notes.is_empty())
            .map(|(path, notes)| Candidate {
                path: path.clone(),
                format: None,
                entries: notes.len(),
                changed: None,
            }),
    );
    if has_git {
        // A candidate farther behind than the maximum freshness bonus cannot reach the top five.
        candidates.sort_by_cached_key(|candidate| std::cmp::Reverse(score(candidate, 0).0));
        let floor = candidates.get(4).map_or(0, |candidate| {
            score(candidate, 0).0.saturating_sub(RECENCY_POINTS)
        });
        for candidate in candidates
            .iter_mut()
            .take_while(|candidate| score(candidate, 0).0 >= floor)
        {
            candidate.changed = git(root)
                .args([
                    "log",
                    "-1",
                    "--no-show-signature",
                    "--no-notes",
                    "--format=%ct",
                    "--",
                ])
                .arg(&candidate.path)
                .output()
                .ok()
                .filter(|output| output.status.success())
                .and_then(|output| String::from_utf8_lossy(&output.stdout).trim().parse().ok());
        }
    }
    (candidates, notes)
}

fn collection(root: &Path, path: &Path, explicit: bool) -> Option<Candidate> {
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if !explicit
        && !matches!(
            ext.as_str(),
            "md" | "markdown" | "csv" | "yaml" | "yml" | "txt"
        )
        && !KEYWORDS.contains(&name.as_str())
    {
        return None;
    }
    if !fs::symlink_metadata(root.join(path)).ok()?.is_file() {
        return None;
    }
    let text = fs::read_to_string(root.join(path)).ok()?;
    let todo_syntax = name == "todo"
        || text.lines().any(|line| {
            let mut words = line.split_whitespace();
            words.next().is_some_and(|first| {
                first == "x"
                    || matches!(first.as_bytes(), [b'(', b'A'..=b'Z', b')'])
                    || first.as_bytes().get(0..5).is_some_and(|head| {
                        head[..4].iter().all(u8::is_ascii_digit) && head[4] == b'-'
                    })
            }) || words.any(|word| word.starts_with("due:") || word.starts_with(['+', '@']))
        });
    let formats: &[_] = match ext.as_str() {
        "md" | "markdown" => &[ImportFormat::Gfm],
        "csv" => &[ImportFormat::Csv],
        "yaml" | "yml" => &[ImportFormat::Yaml],
        "txt" | "" if todo_syntax => &[
            ImportFormat::Gfm,
            ImportFormat::Yaml,
            ImportFormat::Csv,
            ImportFormat::TodoTxt,
        ],
        _ => &[ImportFormat::Gfm, ImportFormat::Yaml, ImportFormat::Csv],
    };
    formats.iter().find_map(|&format| {
        let entries = format.entries(&text);
        (entries > 0).then(|| Candidate {
            path: path.into(),
            format: Some(format),
            entries,
            changed: None,
        })
    })
}

fn destination(root: &Path, candidate: Option<&Candidate>) -> Result<PathBuf, WriteError> {
    let (parent, name) = match candidate {
        Some(candidate) if candidate.format.is_some() => (
            candidate.path.parent().unwrap_or(Path::new("")),
            candidate
                .path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase(),
        ),
        Some(candidate) if candidate.path != Path::new(".") => (
            candidate.path.parent().unwrap_or(Path::new("")),
            format!(
                "{}-tasklode",
                candidate
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            ),
        ),
        Some(_) => (Path::new(""), "notes-tasklode".into()),
        None => (Path::new(".tasklode/boards"), "main".into()),
    };
    let name = if name.is_empty() || matches!(name.as_str(), "." | ".." | ".git" | ".tasklode") {
        "tasks".into()
    } else {
        name
    };
    for n in 0.. {
        let target = parent.join(match n {
            0 => name.clone(),
            1 => format!("{name}-tasklode"),
            _ => format!("{name}-tasklode-{n}"),
        });
        match fs::symlink_metadata(root.join(&target)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(target);
            }
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(file_error(&target, &error));
            }
            _ => {}
        }
    }
    unreachable!("folder names are finite")
}

fn git(root: &Path) -> Command {
    let mut git = Command::new("git");
    git.current_dir(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_NO_LAZY_FETCH", "1")
        .stdin(Stdio::null())
        .args([
            "--no-optional-locks",
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
        ]);
    git
}

fn setup_command(option: &str, root: &Path, explicit_root: bool) -> String {
    if !explicit_root {
        return format!("tasklode setup {option}");
    }
    let root = root.to_string_lossy();
    let escaped = if cfg!(windows) {
        root.replace('\'', "''")
    } else {
        root.replace('\'', "'\\''")
    };
    format!("tasklode setup {option} --root '{escaped}'")
}

fn ask(prompt: &str) -> Result<String, WriteError> {
    let mut out = io::stdout().lock();
    write!(out, "{prompt}")
        .and_then(|()| out.flush())
        .map_err(|error| WriteError::File(format!("stdout: {error}")))?;
    drop(out);
    let mut answer = String::new();
    if io::stdin()
        .read_line(&mut answer)
        .map_err(|error| WriteError::File(format!("stdin: {error}")))?
        == 0
    {
        return Err(WriteError::Refused(
            "setup cancelled at end of input".into(),
        ));
    }
    Ok(answer.trim().into())
}

fn display(path: &Path) -> String {
    single_line(
        &path
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/"),
    )
}

fn file_error(path: &Path, error: &io::Error) -> WriteError {
    WriteError::File(format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn users_step_skips_or_collects_people_and_agents() {
        let suggested = Setup::suggested_user_id("Łucja Example", "local@example.invalid");
        assert_eq!(suggested, "@lucja-example");
        assert_eq!(
            Setup::suggested_user_id("", "Example.Name@example.invalid"),
            "@example-name"
        );
        let mut skip = [""].into_iter();
        assert!(
            choose_users(&suggested, |_| Ok(skip.next().unwrap().into()))
                .unwrap()
                .is_empty()
        );

        for (person, id) in [("y", "@lucja-example"), ("Editor_1", "@editor_1")] {
            let mut answers = [person, "1", "2", "night-shift", ""].into_iter();
            let users = choose_users(&suggested, |_| Ok(answers.next().unwrap().into())).unwrap();
            let ids: Vec<_> = users.iter().map(|user| user.id.as_str()).collect();
            assert_eq!(ids, [id, "@claude", "@codex", "@night-shift"]);
            assert_eq!(users[0].kind, UserKind::Human);
            assert!(users[1..].iter().all(|user| user.kind == UserKind::Agent));
            assert!(users.iter().all(|user| user.email.is_none()));
        }
    }

    #[test]
    fn ranking_uses_content_names_counts_and_recent_history() {
        let now = 90 * DAY;
        let candidate = |path: &str, format, entries, ago: u64| Candidate {
            path: path.into(),
            format,
            entries,
            changed: Some(now - ago * DAY),
        };
        let recent = candidate("docs/TODO.yml", Some(ImportFormat::Yaml), 30, 2);
        let old = candidate("docs/TODO.yml", Some(ImportFormat::Yaml), 30, 60);
        let general = candidate("docs/list.yml", Some(ImportFormat::Yaml), 30, 2);
        let short = candidate("docs/TODO.yml", Some(ImportFormat::Yaml), 1, 2);
        let notes = candidate("docs/tasks", None, 30, 2);
        assert!(score(&recent, now) > score(&old, now));
        assert!(score(&recent, now) > score(&general, now));
        assert!(score(&recent, now) > score(&short, now));
        assert!(score(&recent, now) > score(&notes, now));
    }
}

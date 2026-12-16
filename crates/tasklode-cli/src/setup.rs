use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use tasklode_core::{Config, ImportFormat, NewUser, Setup, SetupSource, UserKind, WriteError};

use crate::args::{BoardLayout, SetupArgs};
use crate::output::{emit, single_line};
use crate::{import_diagnostics, report_adoption, setup_ignore};

const KEYWORDS: &[&str] = &[
    "todo", "tasks", "backlog", "roadmap", "plan", "kanban", "issues",
];
const DAY: u64 = 86_400;
const RECENCY_POINTS: u32 = 14;

#[derive(Clone)]
struct Candidate {
    path: PathBuf,
    format: Option<ImportFormat>,
    entries: usize,
    existing: bool,
    changed: Option<u64>,
}

pub fn run(
    root: &Path,
    explicit_root: bool,
    options: &SetupArgs,
    interactive: bool,
) -> Result<Option<String>, WriteError> {
    let yes = options.yes;
    let root = root
        .canonicalize()
        .map_err(|error| file_error(root, &error))?;
    let existing_config = root.join(".tasklode/config.yml").is_file();
    if existing_config != options.add {
        return Err(WriteError::Refused(if existing_config {
            "configuration already exists; use tasklode setup --add to add boards".into()
        } else {
            "setup --add requires an existing configuration".into()
        }));
    }
    let has_git = git(&root)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .is_ok_and(|out| out.status.success() && out.stdout.starts_with(b"true"));
    let (mut candidates, notes) = detect(&root, has_git, !existing_config);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    candidates.sort_by_cached_key(|candidate| {
        (
            std::cmp::Reverse(candidate.existing),
            std::cmp::Reverse(score(candidate, now)),
            candidate.path.clone(),
        )
    });
    let top = candidates.len().min(5);
    let families: HashSet<_> = candidates[..top].iter().filter_map(family).collect();
    let mut index = 0;
    candidates.retain(|candidate| {
        index += 1;
        index <= top || family(candidate).is_some_and(|key| families.contains(&key))
    });
    let mut family_groups = BTreeMap::<_, Vec<usize>>::new();
    for (index, candidate) in candidates.iter().enumerate() {
        if let Some(key) = family(candidate) {
            family_groups.entry(key).or_default().push(index + 1);
        }
    }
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
        if candidate.existing {
            emit(format!(
                "  {}. Use the existing folder {} ({} task files)",
                i + 1,
                display(&candidate.path),
                candidate.entries
            ))?;
            continue;
        }
        emit(format!(
            "  {}. {} — {} entries ({kind}){age}",
            i + 1,
            display(&candidate.path),
            candidate.entries
        ))?;
    }
    for members in family_groups.values().filter(|members| members.len() > 1) {
        let numbers = members
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        emit(format!("  Sibling task lists: {numbers}"))?;
    }
    let other = candidates.len() + 1;
    let empty = other + 1;
    emit(format!("  {other}. Other path\n  {empty}. Empty board"))?;

    if !yes && !interactive {
        emit(format!(
            "Run {} to accept setup defaults.",
            setup_command(
                if options.add { "--add --yes" } else { "--yes" },
                &root,
                explicit_root
            )
        ))?;
        return Err(WriteError::Refused(
            "setup needs a terminal or --yes".into(),
        ));
    }

    let mut selected = if options.empty {
        Vec::new()
    } else if options.existing_folder.is_some() || !options.source.is_empty() {
        let mut selected = Vec::new();
        if let Some(path) = &options.existing_folder {
            let path = source_path(&root, path, true)?;
            let entries = fs::read_dir(root.join(&path))
                .map_err(|error| file_error(&path, &error))?
                .flatten()
                .filter(|entry| {
                    entry.file_type().is_ok_and(|kind| kind.is_file())
                        && is_task_file(&entry.path())
                })
                .count();
            if entries == 0 {
                return Err(WriteError::Invalid(
                    "no Tasklode task files in that folder".into(),
                ));
            }
            selected.push(existing_candidate(path, entries));
        }
        for path in &options.source {
            selected.push(explicit_candidate(&root, path, &notes, &candidates)?);
        }
        selected
    } else {
        let default = if candidates.is_empty() { empty } else { 1 };
        let answer = if yes {
            String::new()
        } else {
            ask(&format!("Choose sources (comma-separated) [{default}] "))?
        };
        let choices = if answer.is_empty() {
            vec![default]
        } else {
            answer
                .split(',')
                .map(|value| {
                    value
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .filter(|n| (1..=empty).contains(n))
                        .ok_or_else(|| WriteError::Invalid("choose numbers from the list".into()))
                })
                .collect::<Result<Vec<_>, _>>()?
        };
        match choices.as_slice() {
            [choice] if *choice == empty => Vec::new(),
            [choice] if *choice == other => {
                let input = ask("Repository file or folder ")?;
                vec![explicit_candidate(
                    &root,
                    Path::new(&input),
                    &notes,
                    &candidates,
                )?]
            }
            _ if choices.iter().all(|choice| *choice < other) => choices
                .into_iter()
                .map(|choice| candidates[choice - 1].clone())
                .collect(),
            _ => {
                return Err(WriteError::Invalid(
                    "select Other path or Empty board on its own".into(),
                ));
            }
        }
    };
    let mut paths = HashSet::new();
    selected.retain(|candidate| paths.insert(candidate.path.clone()));
    if selected
        .iter()
        .filter(|candidate| candidate.existing)
        .count()
        > 1
    {
        return Err(WriteError::Invalid(
            "select only one existing Tasklode folder".into(),
        ));
    }
    if let Some(index) = selected.iter().position(|candidate| candidate.existing) {
        selected[..=index].rotate_right(1);
    }
    let layout = match options.boards {
        Some(layout) => layout,
        None if selected.len() > 1 && !yes => match ask("Boards: one or separate [one] ")?
            .to_ascii_lowercase()
            .as_str()
        {
            "" | "one" => BoardLayout::One,
            "separate" => BoardLayout::Separate,
            _ => return Err(WriteError::Invalid("choose one or separate".into())),
        },
        None => BoardLayout::One,
    };
    let combined = selected.len() > 1 && matches!(layout, BoardLayout::One);
    if selected.len() > 1
        && selected
            .iter()
            .any(|candidate| candidate.format.is_none() && !candidate.existing)
    {
        return Err(WriteError::Invalid(
            "select a notes folder on its own".into(),
        ));
    }
    let sources = selected
        .iter()
        .map(|candidate| {
            if candidate.format.is_some() {
                fs::read_to_string(root.join(&candidate.path))
                    .map_err(|error| file_error(&candidate.path, &error))
            } else {
                Ok(String::new())
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    let areas: Vec<_> = selected.iter().map(source_area).collect();
    let entries: Vec<_> = selected
        .iter()
        .zip(&sources)
        .zip(&areas)
        .map(|((candidate, source), area)| match candidate.format {
            Some(format) if combined => SetupSource::AreaCollection(source, format, area),
            Some(format) => SetupSource::Collection(source, format),
            None if candidate.existing => SetupSource::Existing,
            None => SetupSource::Notes(&candidate.path, &notes[&candidate.path]),
        })
        .collect();
    let mut ids = HashSet::new();
    let mut reserved = HashSet::new();
    if existing_config {
        for board in Config::load(&root).map_err(WriteError::File)?.boards {
            ids.insert(board.id);
            reserved.insert(board.resolved_path);
        }
    }
    let inputs: Vec<_> = if combined || selected.is_empty() {
        vec![selected.first()]
    } else {
        selected.iter().map(Some).collect()
    };
    let mut folders = Vec::new();
    let mut names = Vec::new();
    for candidate in inputs {
        let (parent, name) = destination_name(candidate);
        let id = (1..)
            .map(|n| {
                if n == 1 {
                    name.clone()
                } else {
                    format!("{name}-{n}")
                }
            })
            .find(|id| ids.insert(id.clone()))
            .expect("board IDs are finite");
        let folder = match candidate {
            Some(candidate) if candidate.existing => candidate.path.clone(),
            _ => destination(&root, &parent, &id, &reserved)?,
        };
        reserved.insert(root.join(&folder));
        folders.push(folder);
        names.push(id);
    }
    let boards: Vec<(&str, &Path, &[SetupSource<'_>])> = if selected.is_empty() {
        vec![(&names[0], &folders[0], &[SetupSource::Empty])]
    } else if combined {
        vec![(&names[0], &folders[0], &entries)]
    } else {
        names
            .iter()
            .zip(&folders)
            .zip(&entries)
            .map(|((id, folder), entry)| {
                (id.as_str(), folder.as_path(), std::slice::from_ref(entry))
            })
            .collect()
    };
    let mut plan = Setup::plan_many(&root, &boards)?;
    let mut imported_areas = std::collections::BTreeSet::new();
    for report in &plan.imports {
        import_diagnostics(report)?;
        imported_areas.extend(report.areas.iter().cloned());
    }
    if !imported_areas.is_empty() {
        emit(single_line(&format!(
            "Areas: {}",
            imported_areas
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        )))?;
    }
    for report in &plan.adoptions {
        let _ = report_adoption(report, false)?;
    }
    let count = plan.columns.values().sum::<usize>();
    let existing = selected.first().filter(|candidate| candidate.existing);
    if existing.is_none() && !selected.is_empty() && count == 0 {
        return Err(WriteError::Invalid(
            "no task files can be created from the selected sources".into(),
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
    counts.push(format!("{} areas", imported_areas.len()));
    let undo = setup_command("--undo", &root, explicit_root);
    if let Some(candidate) = existing {
        emit(format!(
            "Use the existing folder {} with {} task files.",
            display(&candidate.path),
            candidate.entries
        ))?;
    }
    if combined && existing.is_some() {
        emit(format!(
            "Import {count} task files into the existing folder ({}). Undo: {undo}.",
            counts.join(", ")
        ))?;
    } else if existing.is_none() || folders.len() > 1 {
        emit(single_line(&format!(
            "Create {}/ with {count} task files ({}). Undo: {undo}.",
            folders
                .iter()
                .skip(usize::from(existing.is_some()))
                .map(|folder| display(folder))
                .collect::<Vec<_>>()
                .join("/, "),
            counts.join(", "),
        )))?;
    } else {
        emit(format!("Undo: {undo}."))?;
    }
    if !yes
        && !matches!(
            ask("Continue? [y/N] ")?.to_ascii_lowercase().as_str(),
            "y" | "yes"
        )
    {
        emit("Setup cancelled.")?;
        return Ok(None);
    }
    let markable = selected.iter().any(|candidate| {
        candidate
            .format
            .is_some_and(|format| format != ImportFormat::Csv)
    });
    let mark = markable
        && !options.no_mark_migrated
        && (yes
            || options.mark_migrated
            || matches!(
                ask("Mark the source file as migrated? [Y/n] ")?
                    .to_ascii_lowercase()
                    .as_str(),
                "" | "y" | "yes"
            ));
    let import_counts = plan
        .imports
        .iter()
        .map(|report| report.columns.values().sum::<usize>())
        .collect::<Vec<_>>();
    let imports =
        selected
            .iter()
            .zip(&sources)
            .enumerate()
            .filter_map(|(index, (candidate, source))| {
                candidate
                    .format
                    .map(|format| (index, &candidate.path, source, format))
            });
    for ((index, path, source, format), count) in imports.zip(import_counts) {
        if format == ImportFormat::Csv {
            emit(format!(
                "{} stays unchanged (CSV has no standard comment syntax).",
                display(path)
            ))?;
        } else if mark {
            let folder = &folders[if combined { 0 } else { index }];
            plan.mark_migrated(path, source, format, folder, count)?;
        }
    }
    let users = if options.person.is_empty() && options.agent.is_empty() && interactive && !yes {
        let name = git_config(&root, "user.name");
        let email = git_config(&root, "user.email");
        choose_users(&Setup::suggested_user_id(&name, &email), ask)?
    } else {
        options
            .person
            .iter()
            .map(|id| new_user(id, UserKind::Human))
            .chain(options.agent.iter().map(|id| new_user(id, UserKind::Agent)))
            .collect()
    };
    plan = plan.with_users(&root, &users)?;
    let board = plan.board.clone();
    plan.apply(&root)?;
    Ok(Some(board))
}

pub fn add_board(
    root: &Path,
    id: &str,
    folder: &Path,
    import: Option<&Path>,
    format: Option<ImportFormat>,
    dry_run: bool,
) -> Result<(), WriteError> {
    let root = root
        .canonicalize()
        .map_err(|error| file_error(root, &error))?;
    let source;
    let entry = if let Some((path, format)) = import.zip(format) {
        source = fs::read_to_string(root.join(path)).map_err(|error| file_error(path, &error))?;
        SetupSource::Collection(&source, format)
    } else {
        SetupSource::Empty
    };
    let plan = Setup::plan_board_add(&root, id, folder, entry)?;
    for report in &plan.imports {
        import_diagnostics(report)?;
        if report.columns.is_empty() {
            return Err(WriteError::Invalid(
                "no tasks can be imported from the selected source".into(),
            ));
        }
    }
    if !dry_run {
        plan.apply(&root)?;
    }
    Ok(())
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
    let mut users = Vec::new();
    if !person.eq_ignore_ascii_case("n") {
        let id = if person.eq_ignore_ascii_case("y") {
            suggested
        } else {
            &person
        };
        users.push(new_user(id, UserKind::Human));
    }
    loop {
        let agent = ask("Agent ID (1. @claude, 2. @codex, or custom ID; Enter to finish) ")?;
        let id = match agent.as_str() {
            "" => break,
            "1" => "@claude",
            "2" => "@codex",
            id => id,
        };
        let agent = new_user(id, UserKind::Agent);
        if users.iter().any(|entry| entry.id == agent.id) {
            emit("That ID is already selected.")?;
        } else {
            users.push(agent);
        }
    }
    Ok(users)
}

fn new_user(id: &str, kind: UserKind) -> NewUser {
    NewUser {
        id: format!("@{}", id.trim_start_matches('@').to_ascii_lowercase()),
        name: None,
        email: None,
        kind,
        github: None,
        gitlab: None,
    }
}

fn source_path(root: &Path, path: &Path, existing: bool) -> Result<PathBuf, WriteError> {
    let full = root.join(path);
    let canonical = full
        .canonicalize()
        .map_err(|error| file_error(&full, &error))?;
    let relative = canonical
        .strip_prefix(root)
        .map_err(|_| WriteError::Invalid("choose a path inside the repository".into()))?;
    let path = if relative.as_os_str().is_empty() {
        Path::new(".")
    } else {
        relative
    };
    if path
        .components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case(".git"))
        || (path.starts_with(".tasklode") && !(existing && path.starts_with(".tasklode/boards")))
    {
        return Err(WriteError::Invalid(
            "choose a source outside repository metadata".into(),
        ));
    }
    Ok(path.into())
}

fn explicit_candidate(
    root: &Path,
    path: &Path,
    notes: &Notes,
    candidates: &[Candidate],
) -> Result<Candidate, WriteError> {
    let path = source_path(
        root,
        path,
        candidates.iter().any(|candidate| candidate.existing),
    )?;
    if root.join(&path).is_dir() {
        if let Some(candidate) = candidates
            .iter()
            .find(|candidate| candidate.existing && candidate.path == path)
        {
            return Ok(candidate.clone());
        }
        return notes
            .get(&path)
            .map(|notes| Candidate {
                path: path.clone(),
                format: None,
                existing: false,
                entries: notes.len(),
                changed: None,
            })
            .ok_or_else(|| {
                WriteError::Invalid("no eligible Markdown notes in that folder".into())
            });
    }
    collection(root, &path, true).ok_or_else(|| {
        WriteError::Invalid(
            "expected a YAML task list, Markdown checklist, CSV with a title column, or todo.txt"
                .into(),
        )
    })
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

fn family(candidate: &Candidate) -> Option<(PathBuf, &'static str)> {
    candidate.format?;
    let name = stem(&candidate.path);
    let prefix = ["todo", "tasks"].into_iter().find(|prefix| {
        name.strip_prefix(prefix)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '_']))
    })?;
    Some((candidate.path.parent()?.into(), prefix))
}

fn source_area(candidate: &Candidate) -> String {
    let name = stem(&candidate.path);
    let area = family(candidate)
        .and_then(|(_, prefix)| name.strip_prefix(prefix))
        .map(|suffix| suffix.trim_start_matches(['-', '_']))
        .filter(|suffix| !suffix.is_empty())
        .unwrap_or(&name);
    Setup::board_name(area)
}

fn task_list_name(name: &str) -> bool {
    name.starts_with("todo") || name.starts_with("tasks")
}

fn score(candidate: &Candidate, now: u64) -> (u32, u64) {
    let basename = stem(&candidate.path);
    let agent_folder = candidate
        .path
        .components()
        .any(|part| matches!(part.as_os_str().to_str(), Some(".claude" | ".codex")))
        || candidate
            .path
            .ancestors()
            .any(|part| part.ends_with(".github/agents"));
    let named = if candidate.format.is_some() && task_list_name(&basename) {
        100
    } else if KEYWORDS.contains(&basename.as_str()) {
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
        if agent_folder {
            0
        } else {
            1 + named + content + quantity + freshness
        },
        candidate.changed.unwrap_or_default(),
    )
}

type Notes = BTreeMap<PathBuf, HashSet<PathBuf>>;

fn is_task_file(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "md")
        && fs::read_to_string(path).is_ok_and(|text| Setup::is_task_file(&text))
}

fn existing_candidate(path: PathBuf, entries: usize) -> Candidate {
    Candidate {
        path,
        format: None,
        entries,
        changed: None,
        existing: true,
    }
}

fn detect(root: &Path, has_git: bool, find_existing: bool) -> (Vec<Candidate>, Notes) {
    let mut candidates = Vec::new();
    let mut notes = Notes::new();
    let mut existing = BTreeMap::<PathBuf, usize>::new();
    for path in setup_ignore::files(root, find_existing) {
        if path.extension().is_some_and(|ext| ext == "md") {
            let parent = path
                .parent()
                .filter(|path| !path.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            if let Ok(text) = fs::read_to_string(root.join(&path)) {
                if Setup::is_migrated(&text) {
                    continue;
                }
                if Setup::is_task_file(&text) {
                    if find_existing {
                        *existing.entry(parent.into()).or_default() += 1;
                    }
                    continue;
                }
            }
            if !path.starts_with(".tasklode") {
                notes.entry(parent.into()).or_default().insert(path.clone());
            }
        }
        if !path.starts_with(".tasklode") {
            candidates.extend(collection(root, &path, false));
        }
    }
    candidates.extend(
        existing
            .into_iter()
            .map(|(path, entries)| existing_candidate(path, entries)),
    );
    candidates.extend(
        notes
            .iter()
            .filter(|(_, notes)| !notes.is_empty())
            .map(|(path, notes)| Candidate {
                path: path.clone(),
                format: None,
                entries: notes.len(),
                existing: false,
                changed: None,
            }),
    );
    // History can only change a candidate's score by the freshness bonus.
    // Siblings below this cutoff still appear with their filesystem age.
    let mut scores: Vec<_> = candidates
        .iter()
        .filter(|candidate| !candidate.existing)
        .map(|candidate| std::cmp::Reverse(score(candidate, 0).0))
        .collect();
    let floor = if scores.len() > 5 {
        let (_, fifth, _) = scores.select_nth_unstable(4);
        fifth.0.saturating_sub(RECENCY_POINTS)
    } else {
        0
    };
    for candidate in &mut candidates {
        candidate.changed = if has_git && !candidate.existing && score(candidate, 0).0 >= floor {
            git(root)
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
                .and_then(|output| String::from_utf8_lossy(&output.stdout).trim().parse().ok())
        } else {
            None
        };
        candidate.changed = candidate.changed.or_else(|| {
            fs::metadata(root.join(&candidate.path))
                .ok()?
                .modified()
                .ok()?
                .duration_since(UNIX_EPOCH)
                .ok()
                .map(|age| age.as_secs())
        });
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
        && !task_list_name(&name)
    {
        return None;
    }
    if !fs::symlink_metadata(root.join(path)).ok()?.is_file() {
        return None;
    }
    let text = fs::read_to_string(root.join(path)).ok()?;
    if Setup::is_migrated(&text) {
        return None;
    }
    let todo_syntax = name.starts_with("todo")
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
            existing: false,
            entries,
            changed: None,
        })
    })
}

fn destination_name(candidate: Option<&Candidate>) -> (PathBuf, String) {
    match candidate {
        Some(candidate) if candidate.existing => (
            PathBuf::new(),
            Setup::board_name(
                &candidate
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy(),
            ),
        ),
        Some(candidate) if candidate.format.is_some() => (
            candidate.path.parent().unwrap_or(Path::new("")).into(),
            Setup::board_name(&stem(&candidate.path)),
        ),
        Some(candidate) if candidate.path != Path::new(".") => (
            candidate.path.parent().unwrap_or(Path::new("")).into(),
            format!(
                "{}-tasklode",
                Setup::board_name(
                    &candidate
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                )
            ),
        ),
        Some(_) => (PathBuf::new(), "notes-tasklode".into()),
        None => (".tasklode/boards".into(), "todo".into()),
    }
}

fn destination(
    root: &Path,
    parent: &Path,
    name: &str,
    reserved: &HashSet<PathBuf>,
) -> Result<PathBuf, WriteError> {
    for n in 0.. {
        let target = parent.join(match n {
            0 => name.into(),
            1 => format!("{name}-tasklode"),
            _ => format!("{name}-tasklode-{n}"),
        });
        if reserved.contains(&root.join(&target)) {
            continue;
        }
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
    fn source_names_use_safe_lowercase_board_ids_and_folders() {
        let candidate = Candidate {
            path: "docs/TODO-WWW + Ops.yml".into(),
            format: Some(ImportFormat::Yaml),
            entries: 1,
            existing: false,
            changed: None,
        };
        assert_eq!(
            destination_name(Some(&candidate)),
            (PathBuf::from("docs"), "todo-www-ops".into())
        );
        assert_eq!(source_area(&candidate), "www-ops");
    }

    #[test]
    fn ranking_uses_content_names_counts_and_recent_history() {
        let now = 90 * DAY;
        let candidate = |path: &str, format, entries, ago: u64| Candidate {
            path: path.into(),
            format,
            existing: false,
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

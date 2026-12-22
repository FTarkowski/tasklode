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
    let configured = if existing_config {
        Config::load(&root).map_err(WriteError::File)?.boards
    } else {
        Vec::new()
    };
    let explicit_folder = options
        .existing_folder
        .as_deref()
        .map(|path| {
            let folder = tasklode_core::portable_path(path)?;
            source_path(&root, Path::new(&folder), true)
        })
        .transpose()?;
    let (mut candidates, notes, skipped) = detect(
        &root,
        has_git,
        !existing_config,
        configured
            .iter()
            .map(|board| board.path.as_path())
            .chain(explicit_folder.as_deref()),
    );
    for (path, folder) in &skipped {
        if path
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
            && root.join(path).is_file()
        {
            emit(format!(
                "Already imported (skipped): {} -> {}",
                display(path),
                single_line(folder)
            ))?;
        }
    }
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
    let existing_default = candidates
        .first()
        .filter(|candidate| candidate.existing)
        .map(|candidate| parent(&candidate.path).to_path_buf());
    let mut index = 0;
    candidates.retain(|candidate| {
        index += 1;
        index <= top
            || family(candidate).is_some_and(|key| families.contains(&key))
            || existing_default
                .as_ref()
                .is_some_and(|folder| sibling(candidate, folder))
    });
    let mut family_groups = BTreeMap::<_, Vec<usize>>::new();
    for (index, candidate) in candidates.iter().enumerate() {
        if let Some(key) = family(candidate) {
            family_groups.entry(key).or_default().push(index + 1);
        }
    }
    for ((_, prefix), members) in &mut family_groups {
        members.sort_by_cached_key(|&number| {
            let path = &candidates[number - 1].path;
            (stem(path) != *prefix, path)
        });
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
            Some(ImportFormat::Github) => "GitHub Issues",
            Some(ImportFormat::BacklogMd) => "Backlog.md",
            None => "Markdown notes",
        };
        if candidate.existing {
            emit(format!(
                "  {}. Use the existing folder {} ({} {})",
                i + 1,
                display(&candidate.path),
                candidate.entries,
                plural(candidate.entries, "task file", "task files")
            ))?;
            continue;
        }
        emit(format!(
            "  {}. {} — {} {} ({kind}){age}",
            i + 1,
            display(&candidate.path),
            candidate.entries,
            plural(candidate.entries, "entry", "entries")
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
    let suggested: Vec<_> = if let Some(folder) = &existing_default {
        candidates
            .iter()
            .enumerate()
            .filter(|(index, candidate)| *index == 0 || sibling(candidate, folder))
            .map(|(index, _)| index + 1)
            .collect()
    } else if let Some(first) = candidates.first() {
        family(first).map_or_else(|| vec![1], |key| family_groups[&key].clone())
    } else {
        Vec::new()
    };
    let default = if suggested.is_empty() {
        "e".into()
    } else {
        suggested
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    };
    emit(format!(
        "  o. Other path\n  e. Empty board\nSuggested: {default}"
    ))?;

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
        if let Some(path) = explicit_folder {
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
        let answer = if yes {
            String::new()
        } else {
            ask(&format!("Choose sources (comma-separated) [{default}] "))?
        };
        match answer.to_ascii_lowercase().as_str() {
            "e" | "empty" => Vec::new(),
            "o" | "other" => {
                let input = ask("Repository file or folder ")?;
                let candidate = explicit_candidate(&root, Path::new(&input), &notes, &candidates)?;
                if skipped.contains_key(&candidate.path) {
                    return Err(WriteError::Invalid(
                        "that source was already imported".into(),
                    ));
                }
                vec![candidate]
            }
            "" => suggested
                .iter()
                .map(|number| candidates[number - 1].clone())
                .collect(),
            _ => numbers(&answer, candidates.len())?
                .into_iter()
                .map(|number| candidates[number - 1].clone())
                .collect(),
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
    let mut layout = match options.boards {
        Some(layout) => layout,
        None if selected.len() > 1 && !yes => choose_layout(ask, BoardLayout::One)?,
        None => BoardLayout::One,
    };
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
    let markable = selected
        .iter()
        .filter(|candidate| {
            candidate
                .format
                .is_some_and(|format| format != ImportFormat::Csv)
        })
        .count();
    let mut mark = markable > 0
        && !options.no_mark_migrated
        && (yes || options.mark_migrated || choose_migration(ask, markable, true)?);
    let suggested = if interactive && !yes {
        Setup::suggested_user_id(
            &git_config(&root, "user.name"),
            &git_config(&root, "user.email"),
        )
    } else {
        String::new()
    };
    let agents = agent_suggestions(&root);
    let mut people: Vec<_> = options
        .person
        .iter()
        .map(|id| new_user(id, UserKind::Human))
        .collect();
    let mut selected_agents: Vec<_> = options
        .agent
        .iter()
        .map(|id| new_user(id, UserKind::Agent))
        .collect();
    if options.person.is_empty() && options.agent.is_empty() && interactive && !yes {
        people = choose_person(ask, &suggested)?.into_iter().collect();
        selected_agents = choose_agents(ask, &agents, &people)?;
    }
    if has_git
        && git(&root)
            .args(["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])
            .output()
            .is_ok_and(|output| output.status.success())
        && git(&root)
            .args(["status", "--porcelain", "--ignore-submodules=all"])
            .output()
            .is_ok_and(|output| output.status.success() && !output.stdout.is_empty())
    {
        emit(
            "Warning: the Git working tree has uncommitted changes. Setup can be undone with tasklode setup --undo",
        )?;
    }
    if has_git
        && git(&root)
            .args(["check-ignore", "--no-index", "-q", "--", ".tasklode/"])
            .status()
            .is_ok_and(|status| status.success())
    {
        emit(
            ".tasklode/ is ignored by git; board settings will not be shared or backed up. Add !/.tasklode/ to .gitignore, followed by /.tasklode/setup-manifest*.json to keep undo data local.",
        )?;
    }
    let areas: Vec<_> = selected.iter().map(source_area).collect();
    loop {
        let combined = selected.len() > 1 && matches!(layout, BoardLayout::One);
        let entries: Vec<_> = selected
            .iter()
            .zip(&sources)
            .zip(&areas)
            .map(|((candidate, source), area)| match candidate.format {
                Some(format) => SetupSource::FileCollection(
                    source,
                    format,
                    &candidate.path,
                    combined.then_some(area.as_str()),
                ),
                None if candidate.existing => SetupSource::Existing,
                None => SetupSource::Notes(&candidate.path, &notes[&candidate.path]),
            })
            .collect();
        let mut ids = HashSet::new();
        let mut reserved = HashSet::new();
        for board in &configured {
            ids.insert(board.id.clone());
            reserved.insert(board.resolved_path.clone());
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
        emit("Setup plan")?;
        let mut shortened = 0;
        for report in &mut plan.imports {
            report.warnings.retain(|issue| {
                let was_shortened = issue.reason == "shortened title; full text kept in the body";
                shortened += usize::from(was_shortened);
                !was_shortened
            });
            import_diagnostics(report)?;
        }
        for report in &plan.adoptions {
            let _ = report_adoption(report, false)?;
        }
        let existing = selected.first().filter(|candidate| candidate.existing);
        if existing.is_none() && !selected.is_empty() && plan.columns.is_empty() {
            return Err(WriteError::Invalid(
                "no task files can be created from the selected sources".into(),
            ));
        }
        for (index, (folder, count)) in folders.iter().zip(&plan.board_counts).enumerate() {
            if let Some(candidate) = existing.filter(|_| index == 0) {
                let new = if *count > 0 {
                    format!(", {count} new")
                } else {
                    String::new()
                };
                emit(format!(
                    "  Use the existing folder {} ({} existing {}{new})",
                    display(folder),
                    candidate.entries,
                    plural(candidate.entries, "task file", "task files")
                ))?;
            } else if *count > 0 {
                emit(format!(
                    "  Create {}/ with {count} {}",
                    display(folder),
                    plural(*count, "task file", "task files")
                ))?;
            } else {
                emit(format!("  Create {}/", display(folder)))?;
            }
        }
        if !plan.columns.is_empty() {
            let counts = plan
                .columns
                .iter()
                .rev()
                .map(|(status, count)| format!("{count} {status}"))
                .collect::<Vec<_>>();
            emit(format!("  New tasks by status: {}", list(&counts)))?;
        }
        let mut migrations = Vec::new();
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
        let import_counts = plan
            .imports
            .iter()
            .map(|report| report.columns.values().sum::<usize>())
            .collect::<Vec<_>>();
        for ((index, path, source, format), count) in imports.zip(import_counts) {
            if format == ImportFormat::Csv {
                emit(format!(
                    "  {} stays unchanged (CSV has no standard comment syntax).",
                    display(path)
                ))?;
            } else if mark && count > 0 {
                let folder = &folders[if combined { 0 } else { index }];
                plan.mark_migrated(path, source, format, folder, count)?;
                migrations.push(display(path));
            }
        }
        if !migrations.is_empty() {
            emit(format!(
                "  Mark as migrated ({}): {}",
                plural(migrations.len(), "source file", "source files"),
                list(&migrations)
            ))?;
        }
        for (label, users) in [("People", &people), ("Agents", &selected_agents)] {
            if !users.is_empty() {
                let ids = users.iter().map(|user| user.id.clone()).collect::<Vec<_>>();
                emit(format!("  {label}: {}", list(&ids)))?;
            }
        }
        if shortened > 0 {
            emit(format!("  Shortened titles: {shortened}"))?;
        }
        if !plan.areas.is_empty() {
            emit(format!(
                "  Areas: {}",
                list(&plan.areas.iter().cloned().collect::<Vec<_>>())
            ))?;
        }
        let choice = if yes {
            1
        } else {
            choose(
                ask,
                "1. Create  2. Change something  3. Cancel",
                1,
                &[
                    &["create", "continue", "y", "yes"],
                    &["change", "change something"],
                    &["cancel", "n", "no"],
                ],
            )?
        };
        match choice {
            1 => {
                people.append(&mut selected_agents);
                let plan = plan.with_users(&root, &people)?;
                let board = plan.board.clone();
                plan.apply(&root)?;
                if options.no_serve {
                    print_next_steps(&setup_command("--undo", &root, explicit_root))?;
                }
                return Ok(Some(board));
            }
            2 => {
                match choose(
                    ask,
                    "Change: 1. Boards  2. Migration  3. People  4. Agents  5. Back",
                    5,
                    &[
                        &["boards"],
                        &["migration"],
                        &["people"],
                        &["agents"],
                        &["back"],
                    ],
                )? {
                    1 if selected.len() > 1 => layout = choose_layout(ask, layout)?,
                    1 => emit("Board layout requires more than one source.")?,
                    2 if markable > 0 => mark = choose_migration(ask, markable, mark)?,
                    2 => emit("There are no source files to mark as migrated.")?,
                    3 => people = choose_person(ask, &suggested)?.into_iter().collect(),
                    4 => selected_agents = choose_agents(ask, &agents, &people)?,
                    _ => {}
                }
            }
            _ => {
                emit("Setup cancelled.")?;
                return Ok(None);
            }
        }
    }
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
        source = format.read_source(&root.join(path))?;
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

fn choose(
    mut ask: impl FnMut(&str) -> Result<String, WriteError>,
    prompt: &str,
    default: usize,
    aliases: &[&[&str]],
) -> Result<usize, WriteError> {
    let answer = ask(&format!("{prompt} [{default}] "))?.to_ascii_lowercase();
    if answer.is_empty() {
        return Ok(default);
    }
    answer
        .parse::<usize>()
        .ok()
        .filter(|number| (1..=aliases.len()).contains(number))
        .or_else(|| {
            aliases
                .iter()
                .position(|words| words.contains(&answer.as_str()))
                .map(|i| i + 1)
        })
        .ok_or_else(|| WriteError::Invalid("choose an option from the list".into()))
}

fn choose_layout(
    ask: impl FnMut(&str) -> Result<String, WriteError>,
    layout: BoardLayout,
) -> Result<BoardLayout, WriteError> {
    Ok(
        match choose(
            ask,
            "Boards: 1. one board  2. separate boards",
            if matches!(layout, BoardLayout::One) {
                1
            } else {
                2
            },
            &[&["one", "one board"], &["separate", "separate boards"]],
        )? {
            1 => BoardLayout::One,
            _ => BoardLayout::Separate,
        },
    )
}

fn plural(count: usize, one: &'static str, many: &'static str) -> &'static str {
    if count == 1 { one } else { many }
}

fn choose_migration(
    ask: impl FnMut(&str) -> Result<String, WriteError>,
    count: usize,
    mark: bool,
) -> Result<bool, WriteError> {
    Ok(choose(
        ask,
        &format!(
            "Mark the {} as migrated?  1. Yes  2. No",
            plural(count, "source file", "source files")
        ),
        if mark { 1 } else { 2 },
        &[&["y", "yes"], &["n", "no"]],
    )? == 1)
}

fn choose_person(
    mut ask: impl FnMut(&str) -> Result<String, WriteError>,
    suggested: &str,
) -> Result<Option<NewUser>, WriteError> {
    let answer = ask(&format!(
        "Add yourself? Suggested ID from git: {suggested}  1. Yes  2. Use another ID  3. Skip [1] "
    ))?;
    let id = match answer.to_ascii_lowercase().as_str() {
        "" | "1" | "y" | "yes" => suggested.into(),
        "2" | "use another id" => ask("Person ID ")?,
        "3" | "n" | "no" | "skip" => return Ok(None),
        _ => answer,
    };
    Ok(Some(new_user(&id, UserKind::Human)))
}

fn agent_suggestions(root: &Path) -> Vec<&'static str> {
    let known = [
        ("@claude", ".claude", "CLAUDE.md"),
        ("@codex", ".codex", "AGENTS.md"),
    ];
    let detected: Vec<_> = known
        .iter()
        .filter(|(_, dir, file)| root.join(dir).is_dir() || root.join(file).is_file())
        .map(|&(id, _, _)| id)
        .collect();
    if detected.is_empty() {
        known.iter().map(|&(id, _, _)| id).collect()
    } else {
        detected
    }
}

fn choose_agents(
    mut ask: impl FnMut(&str) -> Result<String, WriteError>,
    agents: &[&str],
    people: &[NewUser],
) -> Result<Vec<NewUser>, WriteError> {
    let options = agents
        .iter()
        .enumerate()
        .map(|(index, id)| format!("{}. {id}", index + 1))
        .collect::<Vec<_>>()
        .join("  ");
    let answer = ask(&format!("Agents (comma-separated): {options} [none] "))?;
    if answer.is_empty() || answer.eq_ignore_ascii_case("none") {
        return Ok(Vec::new());
    }
    let mut ids: HashSet<_> = people.iter().map(|user| user.id.clone()).collect();
    let mut users = Vec::new();
    for token in answer
        .split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
    {
        let id = if token.bytes().all(|byte| byte.is_ascii_digit()) {
            agents[numbers(token, agents.len())?[0] - 1]
        } else {
            token
        };
        let user = new_user(id, UserKind::Agent);
        if ids.insert(user.id.clone()) {
            users.push(user);
        }
    }
    Ok(users)
}

fn numbers(answer: &str, max: usize) -> Result<Vec<usize>, WriteError> {
    answer
        .split(',')
        .map(|value| {
            value
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=max).contains(n))
                .ok_or_else(|| WriteError::Invalid("choose numbers from the list".into()))
        })
        .collect()
}

fn list(items: &[String]) -> String {
    single_line(&items.join(", "))
}

pub const NEXT_STEPS: &str = "Next steps:\n  tasklode service install   keep it running after login\n  tasklode help              all commands";

fn print_next_steps(undo: &str) -> Result<(), WriteError> {
    emit(NEXT_STEPS)?;
    emit(format!("Undo setup: {undo}"))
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
    let candidate = fs::symlink_metadata(root.join(&path))
        .ok()
        .filter(|metadata| metadata.is_file())
        .and_then(|_| fs::read_to_string(root.join(&path)).ok())
        .filter(|text| !Setup::is_migrated(text))
        .and_then(|text| collection(&path, &text));
    candidate.ok_or_else(|| {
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

fn parent(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new(""))
}

fn sibling(candidate: &Candidate, folder: &Path) -> bool {
    candidate.format.is_some() && parent(&candidate.path) == folder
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

fn detect<'a>(
    root: &Path,
    has_git: bool,
    find_existing: bool,
    known_folders: impl Iterator<Item = &'a Path>,
) -> (Vec<Candidate>, Notes, BTreeMap<PathBuf, String>) {
    let mut candidates = Vec::new();
    let mut notes = Notes::new();
    let mut existing = BTreeMap::<PathBuf, usize>::new();
    let mut skipped = BTreeMap::new();
    for folder in known_folders {
        for entry in fs::read_dir(root.join(folder))
            .into_iter()
            .flatten()
            .flatten()
        {
            if entry.file_type().is_ok_and(|kind| kind.is_file())
                && entry.path().extension().is_some_and(|ext| ext == "md")
                && let Ok(text) = fs::read_to_string(entry.path())
                && Setup::is_task_file(&text)
                && let Some(source) = Setup::imported_from(&text)
            {
                skipped
                    .entry(source.into())
                    .or_insert_with(|| display(folder));
            }
        }
    }
    for path in setup_ignore::files(root, find_existing) {
        if !collection_name(&path) {
            continue;
        }
        let text = fs::read_to_string(root.join(&path)).ok();
        if let Some(text) = &text
            && Setup::is_migrated(text)
        {
            skipped.insert(
                path,
                Setup::migrated_folder(text).unwrap_or_else(|| "(unknown folder)".into()),
            );
            continue;
        }
        if path.extension().is_some_and(|ext| ext == "md") {
            let parent = path
                .parent()
                .filter(|path| !path.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            if let Some(text) = &text
                && Setup::is_task_file(text)
            {
                if find_existing {
                    *existing.entry(parent.into()).or_default() += 1;
                }
                if let Some(source) = Setup::imported_from(text) {
                    skipped
                        .entry(source.into())
                        .or_insert_with(|| display(parent));
                }
                continue;
            }
            if !path.starts_with(".tasklode") {
                notes.entry(parent.into()).or_default().insert(path.clone());
            }
        }
        if !path.starts_with(".tasklode")
            && let Some(text) = &text
        {
            candidates.extend(collection(&path, text));
        }
    }
    candidates.retain(|candidate| !skipped.contains_key(&candidate.path));
    for paths in notes.values_mut() {
        paths.retain(|path| !skipped.contains_key(path));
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
            #[cfg(windows)]
            let pathspec = candidate.path.to_string_lossy().replace('\\', "/");
            #[cfg(not(windows))]
            let pathspec = &candidate.path;
            git(root)
                .args([
                    "--literal-pathspecs",
                    "log",
                    "-1",
                    "--no-show-signature",
                    "--no-notes",
                    "--format=%ct",
                    "--",
                ])
                .arg(pathspec)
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
    (candidates, notes, skipped)
}

fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

fn collection_name(path: &Path) -> bool {
    let name = stem(path);
    matches!(
        extension(path).as_str(),
        "md" | "markdown" | "csv" | "yaml" | "yml" | "txt"
    ) || KEYWORDS.contains(&name.as_str())
        || task_list_name(&name)
}

fn collection(path: &Path, text: &str) -> Option<Candidate> {
    let ext = extension(path);
    let name = stem(path);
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
        let entries = format.entries(text);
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
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false"]);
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
    fn member_prompts_accept_defaults_numbers_and_legacy_words() {
        let suggested = Setup::suggested_user_id("Łucja Example", "local@example.invalid");
        assert_eq!(suggested, "@lucja-example");
        let person = choose_person(|_| Ok(String::new()), &suggested)
            .unwrap()
            .unwrap();
        assert_eq!(person.id, suggested);
        assert!(
            choose_person(|_| Ok("n".into()), &suggested)
                .unwrap()
                .is_none()
        );
        let mut answers = ["2", "Editor_1"].into_iter();
        let custom = choose_person(|_| Ok(answers.next().unwrap().into()), &suggested)
            .unwrap()
            .unwrap();
        assert_eq!(custom.id, "@editor_1");
        let agents =
            choose_agents(|_| Ok("2,1,2".into()), &["@claude", "@codex"], &[person]).unwrap();
        assert_eq!(
            agents
                .iter()
                .map(|user| user.id.as_str())
                .collect::<Vec<_>>(),
            ["@codex", "@claude"]
        );
        assert!(
            choose_agents(|_| Ok(String::new()), &["@claude"], &[])
                .unwrap()
                .is_empty()
        );
        assert!(choose_agents(|_| Ok("2".into()), &["@claude"], &[]).is_err());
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

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde::{Deserialize, Serialize};
use tasklode_core::{Config, WriteError};

const TASKLODE: &str = ".tasklode/";
const MANIFEST_EXCLUSION: &str = ":(top,exclude,glob).tasklode/setup-manifest*.json";

#[derive(Default, Deserialize)]
pub(super) struct Target {
    board: Option<String>,
    repository: Option<String>,
}

#[derive(Serialize)]
pub(super) struct RepositoryStatus {
    path: String,
    #[serde(flatten)]
    status: GitStatus,
}

struct Repositories<'a> {
    root: PathBuf,
    boards: BTreeMap<PathBuf, Vec<(&'a str, String)>>,
}

struct Scope {
    folders: Vec<String>,
    excluded: Vec<String>,
}

#[derive(Debug, Serialize)]
pub(super) struct GitStatus {
    branch: String,
    ahead: u64,
    behind: u64,
    dirty: Vec<String>,
    task_ids: BTreeMap<String, String>,
    last_commit: Option<Commit>,
    id_prefix: Option<String>,
}

#[derive(Debug, Serialize)]
struct Commit {
    hash: String,
    subject: String,
    author: String,
    date: String,
}

fn git(root: &Path, args: &[&str]) -> Result<Output, WriteError> {
    Command::new("git")
        .current_dir(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_LITERAL_PATHSPECS")
        .env_remove("GIT_GLOB_PATHSPECS")
        .env_remove("GIT_NOGLOB_PATHSPECS")
        .env_remove("GIT_ICASE_PATHSPECS")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .arg("--no-optional-locks")
        .args(args)
        .output()
        .map_err(|error| {
            if error.kind() == ErrorKind::NotFound && root.is_dir() {
                WriteError::NotFound("Git is not installed or is not on PATH.".into())
            } else {
                WriteError::File(format!("Git could not start: {error}"))
            }
        })
}

pub(super) fn email(root: &Path) -> Option<String> {
    config_value(root, "user.email")
}

fn config_value(root: &Path, key: &str) -> Option<String> {
    let output = git(root, &["config", "--get", key]).ok()?;
    let value = std::str::from_utf8(&output.stdout).ok()?.trim();
    (output.status.success() && !value.is_empty()).then(|| value.to_owned())
}

pub(super) fn project_name(root: &Path, configured: Option<String>) -> Option<String> {
    configured.or_else(|| project_folder(root))
}

pub(super) fn project_folder(root: &Path) -> Option<String> {
    let folder = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    Some(folder.file_name()?.to_string_lossy().into_owned())
}

fn checked(output: Output) -> Result<Vec<u8>, WriteError> {
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let error = String::from_utf8_lossy(&output.stderr);
        Err(WriteError::Refused(if error.trim().is_empty() {
            format!("Git exited with {}", output.status)
        } else {
            error.trim().into()
        }))
    }
}

fn ensure_root(root: &Path) -> Result<(), WriteError> {
    let output = git(
        root,
        &["rev-parse", "--is-inside-work-tree", "--show-prefix"],
    )?;
    if output.status.success() && output.stdout == b"true\n\n" {
        Ok(())
    } else if output.status.success() || output.stderr.starts_with(b"fatal: not a git repository") {
        Err(WriteError::NotFound(
            "The Tasklode root is not the root of a Git working tree.".into(),
        ))
    } else {
        checked(output).map(|_| ())
    }
}

fn relative_path(root: &Path, path: &Path) -> Result<String, WriteError> {
    path.strip_prefix(root)
        .ok()
        .and_then(Path::to_str)
        .map(|path| path.replace(MAIN_SEPARATOR, "/"))
        .ok_or_else(|| WriteError::Refused(format!("Cannot use {} as a Git path.", path.display())))
}

fn folder_path(root: &Path, path: &Path) -> Result<String, WriteError> {
    let path = relative_path(root, path)?;
    Ok(if path.is_empty() {
        "./".into()
    } else {
        format!("{path}/")
    })
}

impl<'a> Repositories<'a> {
    fn load(root: PathBuf, config: Option<&'a Config>) -> Result<Self, WriteError> {
        let mut boards = BTreeMap::<_, Vec<_>>::from([(root.clone(), Vec::new())]);
        for board in config.into_iter().flat_map(|config| &config.boards) {
            // An empty board folder may not exist yet. Git resolves it from its nearest directory.
            let folder = board
                .resolved_path
                .ancestors()
                .find(|path| path.is_dir())
                .ok_or_else(|| {
                    WriteError::NotFound(format!("No directory for board `{}`.", board.id))
                })?;
            let output = checked(git(folder, &["rev-parse", "--show-toplevel"])?)?;
            let path = std::str::from_utf8(&output)
                .map_err(|error| WriteError::File(error.to_string()))?;
            let repository = canonical(Path::new(path.strip_suffix('\n').unwrap_or(path)))?;
            relative_path(&root, &repository)?;
            let folder = folder_path(&repository, &board.resolved_path)?;
            boards
                .entry(repository)
                .or_default()
                .push((board.id.as_str(), folder));
        }
        Ok(Self { root, boards })
    }

    fn repository_path(&self, repository: &Path) -> Result<String, WriteError> {
        let path = relative_path(&self.root, repository)?;
        Ok(if path.is_empty() { ".".into() } else { path })
    }

    fn select(
        &self,
        target: &Target,
        config: Option<&Config>,
    ) -> Result<(&Path, Scope), WriteError> {
        if let Some(path) = &target.repository {
            if target.board.is_some() {
                return Err(WriteError::Invalid(
                    "Choose a board or a Git repository.".into(),
                ));
            }
            for repository in self.boards.keys() {
                if self.repository_path(repository)? == *path {
                    return Ok((repository, self.scope(repository, None)?));
                }
            }
            return Err(WriteError::NotFound(
                "Unknown Tasklode Git repository.".into(),
            ));
        }
        if let Some(id) = target
            .board
            .as_deref()
            .or_else(|| config.and_then(Config::default_board_id))
        {
            for (repository, boards) in &self.boards {
                if let Some((_, folder)) = boards.iter().find(|(board, _)| *board == id) {
                    return Ok((repository, self.scope(repository, Some(folder))?));
                }
            }
            return Err(WriteError::NotFound(format!("Unknown board `{id}`.")));
        }
        Ok((&self.root, self.scope(&self.root, None)?))
    }

    fn scope(&self, repository: &Path, board_folder: Option<&str>) -> Result<Scope, WriteError> {
        let mut folders = Vec::new();
        if repository == self.root {
            folders.push(TASKLODE.to_owned());
        }
        let mut excluded = Vec::new();
        for (_, folder) in &self.boards[repository] {
            match board_folder {
                None => folders.push(folder.clone()),
                Some(selected) if selected == folder => folders.push(folder.clone()),
                // The selected path may itself be inside another configured board folder.
                Some(selected) if folder != "./" && !selected.starts_with(folder) => {
                    excluded.push(folder.trim_end_matches('/').to_owned());
                }
                Some(_) => {}
            }
        }
        for nested in self
            .boards
            .keys()
            .filter(|nested| *nested != repository && nested.starts_with(repository))
        {
            excluded.push(relative_path(repository, nested)?);
        }
        folders.sort_unstable();
        folders.dedup();
        Ok(Scope { folders, excluded })
    }
}

fn canonical(path: &Path) -> Result<PathBuf, WriteError> {
    path.canonicalize()
        .map_err(|error| WriteError::File(error.to_string()))
}

fn load(root: &Path) -> Result<(PathBuf, Option<Config>), WriteError> {
    ensure_root(root)?;
    let config = match root.join(".tasklode/config.yml").symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        _ => Some(Config::load(root).map_err(WriteError::File)?),
    };
    Ok((canonical(root)?, config))
}

pub(super) fn status(root: &Path, target: &Target) -> Result<GitStatus, WriteError> {
    let (root, config) = load(root)?;
    let repositories = Repositories::load(root, config.as_ref())?;
    let (repository, scope) = repositories.select(target, config.as_ref())?;
    read_status(repository, config.as_ref(), &scope)
}

pub(super) fn repository_statuses(root: &Path) -> Result<Vec<RepositoryStatus>, WriteError> {
    let (root, config) = load(root)?;
    let repositories = Repositories::load(root, config.as_ref())?;
    repositories
        .boards
        .keys()
        .map(|repository| {
            let scope = repositories.scope(repository, None)?;
            Ok(RepositoryStatus {
                path: repositories.repository_path(repository)?,
                status: read_status(repository, config.as_ref(), &scope)?,
            })
        })
        .collect()
}

fn scoped_git(root: &Path, args: &[&str], scope: &Scope) -> Result<Vec<u8>, WriteError> {
    let mut specs: Vec<_> = scope
        .folders
        .iter()
        .map(|folder| {
            if folder == "./" {
                folder.clone()
            } else {
                format!(":(top,literal){folder}")
            }
        })
        .chain(
            scope
                .excluded
                .iter()
                .map(|path| format!(":(top,exclude,literal){path}")),
        )
        .collect();
    specs.push(MANIFEST_EXCLUSION.to_owned());
    let args: Vec<_> = args
        .iter()
        .copied()
        .chain(["--"])
        .chain(specs.iter().map(String::as_str))
        .collect();
    checked(git(root, &args)?)
}

fn read_status(
    root: &Path,
    config: Option<&Config>,
    scope: &Scope,
) -> Result<GitStatus, WriteError> {
    let output = scoped_git(
        root,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "--ahead-behind",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=dirty",
            "--no-renames",
        ],
        scope,
    )?;
    let mut branch = String::new();
    let mut head = String::new();
    let (mut ahead, mut behind) = (0, 0);
    let mut dirty = Vec::new();
    for record in output.split(|&byte| byte == 0) {
        let record = String::from_utf8_lossy(record);
        if let Some(name) = record.strip_prefix("# branch.head ") {
            branch = name.into();
        } else if let Some(hash) = record.strip_prefix("# branch.oid ") {
            head = hash.into();
        } else if let Some(counts) = record.strip_prefix("# branch.ab +")
            && let Some((a, b)) = counts.split_once(" -")
        {
            ahead = a.parse().unwrap_or(0);
            behind = b.parse().unwrap_or(0);
        } else if let Some(path) = match record.as_bytes().first() {
            Some(b'1') => record.splitn(9, ' ').nth(8),
            Some(b'u') => record.splitn(11, ' ').nth(10),
            Some(b'?') => record.strip_prefix("? "),
            _ => None,
        } {
            dirty.push(path.to_owned());
        }
    }
    dirty.sort();
    let last_commit = if head.is_empty() || head == "(initial)" {
        None
    } else {
        let output = checked(git(
            root,
            &[
                "log",
                "-1",
                "-z",
                "--no-show-signature",
                "--no-notes",
                "--format=%H%x00%s%x00%an%x00%aI",
                &head,
                "--",
            ],
        )?)?;
        let text = String::from_utf8_lossy(&output);
        let mut fields = text.split('\0');
        let mut next = || fields.next().unwrap_or_default().to_owned();
        Some(Commit {
            hash: next(),
            subject: next(),
            author: next(),
            date: next(),
        })
    };
    let task_ids = config.map_or_else(BTreeMap::new, |config| {
        dirty
            .iter()
            .filter_map(|path| {
                config
                    .task_id_at(root, Path::new(path))
                    .map(|id| (path.clone(), id))
            })
            .collect()
    });
    Ok(GitStatus {
        branch,
        ahead,
        behind,
        dirty,
        task_ids,
        last_commit,
        id_prefix: config.map(|config| config.id_prefix.clone()),
    })
}

pub(super) fn commit(root: &Path, target: &Target, message: &str) -> Result<(), WriteError> {
    let message = message.trim();
    if message.is_empty() || message.contains('\0') {
        return Err(WriteError::Invalid("Enter a commit message.".into()));
    }
    let (root, config) = load(root)?;
    let repositories = Repositories::load(root, config.as_ref())?;
    let (repository, mut scope) = repositories.select(target, config.as_ref())?;
    if !checked(git(repository, &["ls-files", "--unmerged", "-z"])?)?.is_empty() {
        return Err(WriteError::Refused(
            "Resolve Git conflicts before committing tasks.".into(),
        ));
    }
    let diff = ["diff", "--cached", "--name-only", "--no-renames", "-z"];
    let staged = checked(git(repository, &diff)?)?;
    if staged != scoped_git(repository, &diff, &scope)? {
        return Err(WriteError::Refused(
            "Other files are staged. Commit or unstage them before committing tasks.".into(),
        ));
    }
    let status = read_status(repository, config.as_ref(), &scope)?;
    let nothing = || WriteError::Refused("No board or Tasklode changes to commit.".into());
    // Name the changed files themselves: Git rejects a pathspec for a folder that never held
    // tracked files, and some Git versions do not add untracked files through a folder pathspec.
    scope.folders = status
        .dirty
        .iter()
        .filter(|path| {
            scope
                .folders
                .iter()
                .any(|folder| folder == "./" || path.starts_with(folder.as_str()))
        })
        .cloned()
        .collect();
    if scope.folders.is_empty() {
        return Err(nothing());
    }
    scoped_git(repository, &["add"], &scope)?;
    if scoped_git(repository, &diff, &scope)?.is_empty() {
        return Err(nothing());
    }
    // Keep the commit scoped even if another Git client stages files after our check.
    scoped_git(repository, &["commit", "-m", message, "--only"], &scope)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs, path::PathBuf};

    struct Repo(PathBuf);

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn git_available() -> bool {
        let output = Command::new("git").arg("--version").output();
        if output
            .as_ref()
            .is_err_and(|e| e.kind() == ErrorKind::NotFound)
        {
            eprintln!("Skipping Git integration test: Git is not installed.");
            return false;
        }
        assert!(output.unwrap().status.success());
        true
    }

    #[test]
    fn project_name_prefers_config_then_folder() {
        if !git_available() {
            return;
        }
        let folder = format!("tasklode-project-test-{}", std::process::id());
        let repo = Repo(env::temp_dir().join(&folder));
        fs::create_dir(&repo.0).unwrap();
        let root = &repo.0;
        assert_eq!(project_name(root, None).as_deref(), Some(folder.as_str()));

        checked(git(root, &["init"]).unwrap()).unwrap();
        assert_eq!(project_name(root, None).as_deref(), Some(folder.as_str()));
        checked(
            git(
                root,
                &[
                    "config",
                    "remote.origin.url",
                    "git@example.invalid:toolbox.git",
                ],
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(project_name(root, None).as_deref(), Some(folder.as_str()));
        fs::create_dir(root.join(".tasklode")).unwrap();
        fs::write(
            root.join(".tasklode/config.yml"),
            "name: 'North Garden'\nstatuses: [todo]\nboards: []\n",
        )
        .unwrap();
        let config = Config::load(root).unwrap();
        assert_eq!(
            project_name(root, config.name).as_deref(),
            Some("North Garden")
        );
    }

    #[test]
    fn status_and_manual_commits_are_scoped_to_configured_folders() {
        if !git_available() {
            return;
        }
        let dir = env::temp_dir().join(format!("tasklode-git-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let repo = Repo(dir);
        let dir = &repo.0;
        let run = |args: &[&str]| checked(git(dir, args).unwrap()).unwrap();

        let target = Target {
            repository: Some(".".into()),
            ..Target::default()
        };
        assert!(matches!(status(dir, &target), Err(WriteError::NotFound(_))));
        run(&["init", "--initial-branch=main"]);
        run(&["config", "user.name", "Test User"]);
        run(&["config", "user.email", "test@example.invalid"]);
        run(&["config", "commit.gpgSign", "false"]);
        run(&["config", "core.hooksPath", ".git/no-hooks"]);
        fs::create_dir_all(dir.join(".tasklode/boards/main")).unwrap();
        assert!(matches!(
            status(&dir.join(".tasklode"), &target),
            Err(WriteError::NotFound(_))
        ));
        let task = ".tasklode/boards/main/TL-7-with spaces.md";
        let adopted = "docs/todo/written-before-tasklode.md";
        let second = "docs/[next]/TL-9-review.md";
        let config_path = ".tasklode/config.yml";
        for folder in ["docs/todo", "docs/todo-extra", "docs/[next]", "docs/n"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        #[cfg(unix)]
        let notes_folder = {
            std::os::unix::fs::symlink("todo", dir.join("docs/notes-link")).unwrap();
            r"./docs\notes-link"
        };
        #[cfg(not(unix))]
        let notes_folder = r"./docs\\todo\\";
        fs::write(
            dir.join(config_path),
            format!("statuses: [todo]\nboards:\n  - {{ id: main, path: .tasklode/boards/main }}\n  - {{ id: notes, path: {notes_folder} }}\n  - {{ id: review, path: 'docs/[next]' }}\n  - {{ id: empty, path: docs/empty }}\n"),
        )
        .unwrap();
        fs::write(dir.join(task), "task one").unwrap();
        fs::write(dir.join(adopted), "---\ntype: task\nid: TL-8\ntitle: Existing note\ntask_status: todo\ncreated: 2000-01-01\n---\n").unwrap();
        fs::write(dir.join(second), "review").unwrap();
        let unrelated = "docs/todo-extra/unrelated.txt";
        fs::write(dir.join(unrelated), "keep out").unwrap();
        fs::write(dir.join("docs/n/unrelated.txt"), "keep out").unwrap();
        let git = status(dir, &target).unwrap();
        assert_eq!(git.branch, "main");
        assert_eq!((git.ahead, git.behind), (0, 0));
        assert!(git.last_commit.is_none());
        assert_eq!(git.dirty, [task, config_path, second, adopted]);
        assert_eq!(git.task_ids.get(adopted).map(String::as_str), Some("TL-8"));

        run(&["add", "--", unrelated]);
        assert!(
            matches!(commit(dir, &target, "Refuse"), Err(WriteError::Refused(message)) if message.contains("Other files"))
        );
        assert_eq!(
            run(&["diff", "--cached", "--name-only"]),
            format!("{unrelated}\n").as_bytes()
        );
        run(&["rm", "--cached", "--", unrelated]);
        commit(dir, &target, "Update tasks: TL-7, TL-8, TL-9").unwrap();
        let git = status(dir, &target).unwrap();
        assert!(git.dirty.is_empty());
        let last = git.last_commit.unwrap();
        assert_eq!(last.subject, "Update tasks: TL-7, TL-8, TL-9");
        assert_eq!(last.author, "Test User");
        assert!(last.date.contains('T'));
        assert_eq!(
            run(&["ls-tree", "-r", "--name-only", "-z", "HEAD"]),
            format!("{task}\0{config_path}\0{second}\0{adopted}\0").as_bytes()
        );
        assert!(dir.join(unrelated).is_file());
        assert!(
            matches!(commit(dir, &target, "Nothing"), Err(WriteError::Refused(message)) if message.starts_with("No board or Tasklode changes"))
        );

        run(&[
            "config",
            "remote.origin.url",
            "https://example.invalid/repo",
        ]);
        run(&[
            "config",
            "remote.origin.fetch",
            "+refs/heads/*:refs/remotes/origin/*",
        ]);
        run(&["update-ref", "refs/remotes/origin/main", &last.hash]);
        run(&["config", "branch.main.remote", "origin"]);
        run(&["config", "branch.main.merge", "refs/heads/main"]);
        fs::remove_file(dir.join(adopted)).unwrap();
        assert_eq!(status(dir, &target).unwrap().dirty, [adopted]);
        commit(dir, &target, "-m is part of the message").unwrap();
        let git = status(dir, &target).unwrap();
        assert!(git.dirty.is_empty());
        assert_eq!((git.ahead, git.behind), (1, 0));
        assert_eq!(
            git.last_commit.unwrap().subject,
            "-m is part of the message"
        );
    }
    #[tokio::test]
    async fn nested_boards_use_their_own_repository_and_commit_scope() {
        use axum::{
            body::{Body, to_bytes},
            http::{Request, StatusCode},
        };
        use tower::ServiceExt;

        if !git_available() {
            return;
        }
        let repo =
            Repo(env::temp_dir().join(format!("tasklode-nested-git-test-{}", std::process::id())));
        let outer = &repo.0;
        let inner = outer.join("docs/project");
        for folder in [
            inner.join("todo"),
            inner.join("other"),
            outer.join(".tasklode/boards/main"),
            outer.join(".tasklode/boards/second"),
        ] {
            fs::create_dir_all(folder).unwrap();
        }
        let run = |root: &Path, args: &[&str]| checked(git(root, args).unwrap()).unwrap();
        for (root, branch) in [(outer.as_path(), "main"), (&inner, "project")] {
            run(root, &["init", "--initial-branch", branch]);
            run(root, &["config", "user.name", "Test User"]);
            run(root, &["config", "user.email", "test@example.invalid"]);
            run(root, &["config", "commit.gpgSign", "false"]);
            run(root, &["config", "core.hooksPath", ".git/no-hooks"]);
        }
        fs::write(
            outer.join(".gitignore"),
            "/docs/project/
",
        )
        .unwrap();
        fs::write(
            outer.join(".tasklode/setup-manifest.json"),
            "tracked undo data",
        )
        .unwrap();
        run(
            outer,
            &["add", "--", ".gitignore", ".tasklode/setup-manifest.json"],
        );
        run(outer, &["commit", "-m", "Initial outer commit"]);
        run(
            &inner,
            &["commit", "--allow-empty", "-m", "Initial inner commit"],
        );

        let config_path = ".tasklode/config.yml";
        fs::write(
            outer.join(config_path),
            "statuses: [todo]
default_board: todo
boards:
  - { id: main, path: .tasklode/boards/main }
  - { id: todo, path: docs/project/todo }
  - { id: other, path: docs/project/other }
  - { id: second, path: .tasklode/boards/second }
",
        )
        .unwrap();
        let todo = "todo/adopted.md";
        let other = "other/TL-2-other.md";
        let main = ".tasklode/boards/main/TL-3-main.md";
        let second = ".tasklode/boards/second/TL-4-second.md";
        let manifest = ".tasklode/setup-manifest-2.json";
        let todo_contents = "---
type: task
id: TL-1
title: Label the seed tray
task_status: todo
created: 2000-01-01
---
";
        fs::write(inner.join(todo), todo_contents).unwrap();
        fs::write(inner.join(other), "another board").unwrap();
        fs::write(inner.join("unrelated.txt"), "outside the boards").unwrap();
        for (path, text) in [
            (main, "main board"),
            (second, "second board"),
            (manifest, "numbered undo data"),
            (".tasklode/setup-manifest.json", "updated undo data"),
        ] {
            fs::write(outer.join(path), text).unwrap();
        }
        let outer_head = run(outer, &["rev-parse", "HEAD"]);
        let outer_status = run(outer, &["status", "--porcelain", "--untracked-files=all"]);
        let inner_head = run(&inner, &["rev-parse", "HEAD"]);
        let target = Target {
            board: Some("todo".into()),
            ..Target::default()
        };
        let current = status(outer, &target).unwrap();
        assert_eq!(current.branch, "project");
        assert_eq!(current.dirty, [todo]);
        assert_eq!(current.task_ids[todo], "TL-1");
        assert_eq!(status(outer, &Target::default()).unwrap().dirty, [todo]);
        let main_target = Target {
            board: Some("main".into()),
            ..Target::default()
        };
        assert_eq!(
            status(outer, &main_target).unwrap().dirty,
            [main, config_path]
        );

        let repositories = repository_statuses(outer).unwrap();
        assert_eq!(repositories.len(), 2);
        assert_eq!(repositories[0].path, ".");
        assert_eq!(repositories[0].status.dirty, [main, second, config_path]);
        assert_eq!(repositories[1].path, "docs/project");
        assert_eq!(repositories[1].status.dirty, [other, todo]);

        for path in ["unrelated.txt", other] {
            run(&inner, &["add", "--", path]);
            assert!(
                matches!(commit(outer, &target, "Refuse"), Err(WriteError::Refused(message)) if message.contains("Other files"))
            );
            assert_eq!(run(&inner, &["rev-parse", "HEAD"]), inner_head);
            run(&inner, &["rm", "--cached", "--", path]);
        }

        let app = crate::router(outer.clone(), 4280, false);
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/git?board=todo")
                    .header("Host", "localhost:4280")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["dirty"], serde_json::json!([todo]));
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/git/commit?board=todo")
                    .header("Host", "localhost:4280")
                    .header("Origin", "http://localhost:4280")
                    .header("Content-Type", "application/json")
                    .body(Body::from(r#"{"message":"Update tasks: TL-1"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let code = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let state = |args: &[&str]| String::from_utf8_lossy(&run(&inner, args)).into_owned();
        let probe = |args: &[&str]| {
            let output = git(&inner, args).unwrap();
            format!(
                "{:?} -> {} {}{}",
                args,
                output.status,
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        };
        let probes = if code == StatusCode::NO_CONTENT {
            String::new()
        } else {
            [
                probe(&[
                    "status",
                    "--porcelain=v2",
                    "-z",
                    "--untracked-files=all",
                    "--",
                    ":(top,literal)todo/",
                    MANIFEST_EXCLUSION,
                ]),
                probe(&[
                    "add",
                    "--",
                    ":(top,literal)todo/adopted.md",
                    MANIFEST_EXCLUSION,
                ]),
                probe(&["diff", "--cached", "--name-only"]),
                probe(&["add", "--", "todo/adopted.md"]),
                probe(&["diff", "--cached", "--name-only"]),
            ]
            .join("\n")
        };
        assert_eq!(
            code,
            StatusCode::NO_CONTENT,
            "{}\nstatus:\n{}\nstaged:\n{}\nversion: {}\nprobes:\n{}",
            String::from_utf8_lossy(&body),
            state(&["status", "--porcelain", "--untracked-files=all"]),
            state(&["diff", "--cached", "--name-only"]),
            state(&["version"]),
            probes,
        );
        assert_ne!(run(&inner, &["rev-parse", "HEAD"]), inner_head);
        assert_eq!(
            run(&inner, &["ls-tree", "-r", "--name-only", "HEAD"]),
            b"todo/adopted.md
"
        );
        assert_eq!(
            fs::read(inner.join(todo)).unwrap(),
            todo_contents.as_bytes()
        );
        assert_eq!(run(outer, &["rev-parse", "HEAD"]), outer_head);
        assert_eq!(
            run(outer, &["status", "--porcelain", "--untracked-files=all"]),
            outer_status
        );
        assert_eq!(status(outer, &target).unwrap().dirty, Vec::<String>::new());

        let inner_target = Target {
            repository: Some("docs/project".into()),
            ..Target::default()
        };
        commit(
            outer,
            &inner_target,
            "Commit remaining project board changes",
        )
        .unwrap();
        assert_eq!(
            run(
                &inner,
                &["diff-tree", "--no-commit-id", "-r", "--name-only", "HEAD"]
            ),
            b"other/TL-2-other.md
"
        );
        assert_eq!(run(outer, &["rev-parse", "HEAD"]), outer_head);

        run(outer, &["add", "--", manifest]);
        assert!(
            matches!(commit(outer, &main_target, "Refuse"), Err(WriteError::Refused(message)) if message.contains("Other files"))
        );
        run(outer, &["rm", "--cached", "--", manifest]);
        commit(outer, &main_target, "Commit main board and settings").unwrap();
        assert_eq!(
            run(
                outer,
                &["diff-tree", "--no-commit-id", "-r", "--name-only", "HEAD"]
            ),
            b".tasklode/boards/main/TL-3-main.md
.tasklode/config.yml
"
        );
        assert_eq!(
            fs::read(outer.join(manifest)).unwrap(),
            b"numbered undo data"
        );

        let config = fs::read_to_string(outer.join(config_path)).unwrap();
        fs::write(
            outer.join(config_path),
            format!("{config}  - {{ id: project, path: docs/project }}\n"),
        )
        .unwrap();
        let project_target = Target {
            board: Some("project".into()),
            ..Target::default()
        };
        assert_eq!(
            status(outer, &project_target).unwrap().dirty,
            ["unrelated.txt"]
        );
        commit(
            outer,
            &project_target,
            "Commit a board at the repository root",
        )
        .unwrap();
        assert_eq!(
            run(
                &inner,
                &["diff-tree", "--no-commit-id", "-r", "--name-only", "HEAD"]
            ),
            b"unrelated.txt\n"
        );
    }
}

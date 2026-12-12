use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{MAIN_SEPARATOR, Path};
use std::process::{Command, Output, Stdio};

use serde::Serialize;
use tasklode_core::{Config, WriteError};

const TASKLODE: &str = ".tasklode/";

#[derive(Debug, Serialize)]
pub(super) struct GitStatus {
    branch: String,
    ahead: u64,
    behind: u64,
    dirty: Vec<String>,
    task_ids: BTreeMap<String, String>,
    last_commit: Option<Commit>,
    id_prefix: Option<String>,
    #[serde(skip)]
    unmerged: bool,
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
    configured
        .or_else(|| {
            ensure_root(root).ok()?;
            let url = config_value(root, "remote.origin.url")?;
            origin_name(&url).map(str::to_owned)
        })
        .or_else(|| {
            let folder = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
            Some(folder.file_name()?.to_string_lossy().into_owned())
        })
}

fn origin_name(url: &str) -> Option<&str> {
    let path = if let Some((_, rest)) = url.split_once("://") {
        let (_, path) = rest.split(['?', '#']).next()?.split_once('/')?;
        path
    } else {
        // Git also accepts SCP-style remotes and local filesystem paths.
        url.split_once("]:")
            .or_else(|| url.split_once(':'))
            .filter(|(host, _)| !host.contains(['/', '\\']))
            .map_or(url, |(_, path)| path)
    };
    let name = path.rsplit(['/', '\\']).find(|part| !part.is_empty())?;
    let name = name.strip_suffix(".git").unwrap_or(name);
    (!matches!(name, "" | "." | "..")).then_some(name)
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

pub(super) fn status(root: &Path) -> Result<GitStatus, WriteError> {
    ensure_root(root)?;
    let config = Config::load(root).ok();
    read_status(root, config.as_ref(), &scope(root, config.as_ref())?)
}

fn scope(root: &Path, config: Option<&Config>) -> Result<Vec<String>, WriteError> {
    let mut paths = vec![TASKLODE.to_owned()];
    let root = root
        .canonicalize()
        .map_err(|error| WriteError::File(error.to_string()))?;
    for board in config.into_iter().flat_map(|config| &config.boards) {
        let path = board
            .resolved_path
            .strip_prefix(&root)
            .ok()
            .and_then(Path::to_str)
            .ok_or_else(|| {
                WriteError::Refused(format!("Cannot use board `{}` as a Git path.", board.id))
            })?
            .replace(MAIN_SEPARATOR, "/");
        let path = path.trim_end_matches('/');
        paths.push(if path.is_empty() {
            "./".into()
        } else {
            format!("{path}/")
        });
    }
    paths.sort_unstable();
    paths.dedup();
    Ok(paths)
}

fn contains_path(folder: &str, path: &[u8]) -> bool {
    folder == "./" || path.starts_with(folder.as_bytes())
}

fn scoped_git(root: &Path, args: &[&str], paths: &[String]) -> Result<Vec<u8>, WriteError> {
    let args: Vec<_> = ["--literal-pathspecs"]
        .into_iter()
        .chain(args.iter().copied())
        .chain(["--"])
        .chain(paths.iter().map(String::as_str))
        .collect();
    checked(git(root, &args)?)
}

fn read_status(
    root: &Path,
    config: Option<&Config>,
    paths: &[String],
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
        paths,
    )?;
    let mut branch = String::new();
    let mut head = String::new();
    let (mut ahead, mut behind) = (0, 0);
    let mut dirty = Vec::new();
    let mut unmerged = false;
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
            Some(b'u') => {
                unmerged = true;
                record.splitn(11, ' ').nth(10)
            }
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
        unmerged,
    })
}

pub(super) fn commit(root: &Path, message: &str) -> Result<(), WriteError> {
    let message = message.trim();
    if message.is_empty() || message.contains('\0') {
        return Err(WriteError::Invalid("Enter a commit message.".into()));
    }
    ensure_root(root)?;
    let config = Config::load(root).ok();
    let mut paths = scope(root, config.as_ref())?;
    let status = read_status(root, config.as_ref(), &paths)?;
    let staged = checked(git(
        root,
        &[
            "diff",
            "--cached",
            "--name-only",
            "--no-renames",
            "-z",
            "--",
        ],
    )?)?;
    if staged
        .split(|&byte| byte == 0)
        .any(|path| !path.is_empty() && !paths.iter().any(|folder| contains_path(folder, path)))
    {
        return Err(WriteError::Refused(
            "Other files are staged. Commit or unstage them before committing tasks.".into(),
        ));
    }
    if status.unmerged {
        return Err(WriteError::Refused(
            "Resolve Git conflicts before committing tasks.".into(),
        ));
    }
    let nothing = || WriteError::Refused("No board or Tasklode changes to commit.".into());
    // Git rejects a pathspec for a board folder that has never contained tracked files.
    paths.retain(|folder| {
        status
            .dirty
            .iter()
            .any(|path| contains_path(folder, path.as_bytes()))
    });
    if paths.is_empty() {
        return Err(nothing());
    }
    scoped_git(root, &["add"], &paths)?;
    let staged = scoped_git(root, &["diff", "--cached", "--name-only", "-z"], &paths)?;
    if staged.is_empty() {
        return Err(nothing());
    }
    // Keep the commit scoped even if another Git client stages files after our check.
    scoped_git(root, &["commit", "-m", message, "--only"], &paths)?;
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
    fn project_name_prefers_config_then_origin_then_folder() {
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
        for (url, name) in [
            (
                "https://example.invalid/team/greenhouse.git?ref=main",
                "greenhouse",
            ),
            ("git@[2001:db8::1]:team/workbench.git", "workbench"),
            ("ssh://git@example.invalid:2222/samples/ledger/", "ledger"),
            ("file:///srv/repos/workshop.git", "workshop"),
            ("./local/plan:draft.git", "plan:draft"),
            ("https://example.invalid", folder.as_str()),
            ("git@example.invalid:toolbox.git", "toolbox"),
        ] {
            checked(git(root, &["config", "remote.origin.url", url]).unwrap()).unwrap();
            assert_eq!(project_name(root, None).as_deref(), Some(name));
        }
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

        assert!(matches!(status(dir), Err(WriteError::NotFound(_))));
        run(&["init", "--initial-branch=main"]);
        run(&["config", "user.name", "Test User"]);
        run(&["config", "user.email", "test@example.invalid"]);
        run(&["config", "commit.gpgSign", "false"]);
        run(&["config", "core.hooksPath", ".git/no-hooks"]);
        fs::create_dir_all(dir.join(".tasklode/boards/main")).unwrap();
        assert!(matches!(
            status(&dir.join(".tasklode")),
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
            "./docs/notes-link"
        };
        #[cfg(not(unix))]
        let notes_folder = "./docs/todo";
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
        let git = status(dir).unwrap();
        assert_eq!(git.branch, "main");
        assert_eq!((git.ahead, git.behind), (0, 0));
        assert!(git.last_commit.is_none());
        assert_eq!(git.dirty, [task, config_path, second, adopted]);
        assert_eq!(git.task_ids.get(adopted).map(String::as_str), Some("TL-8"));

        run(&["add", "--", unrelated]);
        assert!(
            matches!(commit(dir, "Refuse"), Err(WriteError::Refused(message)) if message.contains("Other files"))
        );
        assert_eq!(
            run(&["diff", "--cached", "--name-only"]),
            format!("{unrelated}\n").as_bytes()
        );
        run(&["rm", "--cached", "--", unrelated]);
        commit(dir, "Update tasks: TL-7, TL-8, TL-9").unwrap();
        let git = status(dir).unwrap();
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
            matches!(commit(dir, "Nothing"), Err(WriteError::Refused(message)) if message.starts_with("No board or Tasklode changes"))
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
        assert_eq!(status(dir).unwrap().dirty, [adopted]);
        commit(dir, "-m is part of the message").unwrap();
        let git = status(dir).unwrap();
        assert!(git.dirty.is_empty());
        assert_eq!((git.ahead, git.behind), (1, 0));
        assert_eq!(
            git.last_commit.unwrap().subject,
            "-m is part of the message"
        );
    }
}

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::Path;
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
    let output = git(root, &["config", "user.email"]).ok()?;
    let value = std::str::from_utf8(&output.stdout).ok()?.trim();
    (output.status.success() && !value.is_empty()).then(|| value.to_owned())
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
    let output = checked(git(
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
            "--",
            TASKLODE,
        ],
    )?)?;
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
    let config = Config::load(root).ok();
    let task_ids = config.as_ref().map_or_else(BTreeMap::new, |config| {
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
        id_prefix: config.map(|config| config.id_prefix),
        unmerged,
    })
}

pub(super) fn commit(root: &Path, message: &str) -> Result<(), WriteError> {
    let message = message.trim();
    if message.is_empty() || message.contains('\0') {
        return Err(WriteError::Invalid("Enter a commit message.".into()));
    }
    let status = status(root)?;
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
        .any(|path| !path.is_empty() && !path.starts_with(TASKLODE.as_bytes()))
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
    let nothing = || WriteError::Refused("No changes under .tasklode/ to commit.".into());
    if status.dirty.is_empty() {
        return Err(nothing());
    }
    checked(git(root, &["add", "--", TASKLODE])?)?;
    let staged = checked(git(
        root,
        &["diff", "--cached", "--name-only", "-z", "--", TASKLODE],
    )?)?;
    if staged.is_empty() {
        return Err(nothing());
    }
    // Keep the commit scoped even if another Git client stages files after our check.
    checked(git(
        root,
        &["commit", "-m", message, "--only", "--", TASKLODE],
    )?)?;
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

    #[test]
    fn status_and_manual_commits_are_scoped_to_tasklode() {
        let output = Command::new("git").arg("--version").output();
        if output
            .as_ref()
            .is_err_and(|e| e.kind() == ErrorKind::NotFound)
        {
            eprintln!("Skipping Git integration test: Git is not installed.");
            return;
        }
        assert!(output.unwrap().status.success());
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
        fs::write(dir.join(task), "task one").unwrap();
        fs::write(dir.join("unrelated.txt"), "keep out").unwrap();
        let git = status(dir).unwrap();
        assert_eq!(git.branch, "main");
        assert_eq!((git.ahead, git.behind), (0, 0));
        assert!(git.last_commit.is_none());
        assert_eq!(git.dirty, [task]);

        run(&["add", "--", "unrelated.txt"]);
        assert!(
            matches!(commit(dir, "Refuse"), Err(WriteError::Refused(message)) if message.contains("Other files"))
        );
        assert_eq!(
            run(&["diff", "--cached", "--name-only"]),
            b"unrelated.txt\n"
        );
        run(&["rm", "--cached", "--", "unrelated.txt"]);
        commit(dir, "Update tasks: TL-7").unwrap();
        let git = status(dir).unwrap();
        assert!(git.dirty.is_empty());
        let last = git.last_commit.unwrap();
        assert_eq!(last.subject, "Update tasks: TL-7");
        assert_eq!(last.author, "Test User");
        assert!(last.date.contains('T'));
        assert_eq!(
            run(&["ls-tree", "-r", "--name-only", "-z", "HEAD"]),
            [task.as_bytes(), b"\0"].concat()
        );
        assert!(dir.join("unrelated.txt").is_file());
        assert!(
            matches!(commit(dir, "Nothing"), Err(WriteError::Refused(message)) if message.contains("No changes"))
        );

        let adopted = ".tasklode/boards/main/written-before-tasklode.md";
        let config_path = dir.join(".tasklode/config.yml");
        fs::write(
            &config_path,
            "statuses: [todo]\nboards: [{ id: main, path: .tasklode/boards/main }]\n",
        )
        .unwrap();
        fs::write(dir.join(adopted), "---\ntype: task\nid: TL-8\ntitle: Existing note\ntask_status: todo\ncreated: 2000-01-01\n---\n").unwrap();
        assert_eq!(
            status(dir)
                .unwrap()
                .task_ids
                .get(adopted)
                .map(String::as_str),
            Some("TL-8")
        );
        fs::remove_file(dir.join(adopted)).unwrap();
        fs::remove_file(config_path).unwrap();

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
        fs::remove_file(dir.join(task)).unwrap();
        assert_eq!(status(dir).unwrap().dirty, [task]);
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

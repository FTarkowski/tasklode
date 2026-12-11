use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

const MAIN: &str = ".tasklode/boards/main";
const TL2: &str = "TL-2-login-form.md";
const TL4: &str = "TL-4-slow-search.md";
const TL6: &str = "TL-6-broken-file.md";

struct Repo(PathBuf);

impl Repo {
    fn demo() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("tasklode-cli-{}-{id}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let repo = Self(dir);
        copy(
            Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/demo")),
            &repo.0,
        );
        repo
    }

    fn task(&self, name: &str) -> PathBuf {
        self.0.join(MAIN).join(name)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_tasklode"));
        cmd.current_dir(&self.0).args(args);
        cmd
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    fn text(&self, args: &[&str]) -> String {
        success(self.run(args))
    }

    fn json(&self, args: &[&str]) -> Value {
        let mut cmd = self.command(args);
        let out = cmd.arg("--json").output().unwrap();
        serde_json::from_str(&success(out)).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn success(out: Output) -> String {
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

fn ids(cards: &Value) -> Vec<&str> {
    cards
        .as_array()
        .unwrap()
        .iter()
        .map(|card| card["id"].as_str().unwrap())
        .collect()
}

#[test]
fn appends_a_note_as_a_configured_user() {
    let repo = Repo::demo();
    let data = repo.json(&["note", "#2", "Checked the logs", "--author", "@coder-bot"]);
    assert_eq!(data["id"], "TL-2");
    assert!(
        data["body"]
            .as_str()
            .unwrap()
            .ends_with(" @coder-bot: Checked the logs\n")
    );
    let current = fs::read_to_string(repo.task(TL2)).unwrap();
    assert!(current.ends_with(data["body"].as_str().unwrap()));
}

#[test]
fn lists_in_column_order_and_combines_filters() {
    let repo = Repo::demo();
    let table = repo.text(&["list"]);
    let mut lines = table.lines();
    assert_eq!(
        lines.next().unwrap().split_whitespace().collect::<Vec<_>>(),
        ["ID", "STATUS", "PRIORITY", "ASSIGNEES", "TITLE",]
    );
    assert_eq!(
        lines
            .map(|line| line.split_whitespace().next().unwrap())
            .collect::<Vec<_>>(),
        ["TL-3", "TL-5", "TL-2", "TL-4", "TL-1",]
    );
    assert!(table.contains("Password reset by email"));
    let list = repo.json(&["list"]);
    assert_eq!(ids(&list), ["TL-3", "TL-5", "TL-2", "TL-4", "TL-1"]);
    assert_eq!(
        list[2],
        json!({
            "id": "TL-2", "title": "Login form", "status": "in-progress",
            "path": format!("{MAIN}/{TL2}"), "assignees": ["@coder-bot"], "tags": ["ui", "auth"],
            "priority": "high", "due": "2026-12-18", "rank": "0|i00000", "updated": null
        })
    );
    assert_eq!(
        ids(&repo.json(&["list", "--status", "done", "--status", "todo"])),
        ["TL-3", "TL-5", "TL-1"]
    );
    assert_eq!(
        ids(&repo.json(&[
            "list",
            "--status",
            "todo",
            "--status",
            "in-progress",
            "--assignee",
            "@coder-bot",
            "--tag",
            "ui",
            "--priority",
            "high",
        ])),
        ["TL-2"]
    );
    assert!(ids(&repo.json(&["list", "--archived"])).is_empty());
}

#[test]
fn shows_the_task_details_payload() {
    let repo = Repo::demo();
    let card = repo.json(&["list"])[2].clone();
    let show = repo.json(&["show", "TL-2"]);
    let body = fs::read_to_string(repo.task(TL2))
        .unwrap()
        .split_once("\n---\n")
        .unwrap()
        .1
        .to_owned();
    assert_eq!(show["created"], "2026-12-05");
    assert_eq!(show["updated"], Value::Null);
    assert_eq!(show["body"], body);
    assert!(!show["version"].as_str().unwrap().is_empty());
    for (key, value) in card.as_object().unwrap() {
        assert_eq!(&show[key], value);
    }
    assert!(repo.text(&["show", "TL-2"]).ends_with(&body));
    for alias in ["2", "#2", "tL-2"] {
        assert_eq!(repo.json(&["show", alias]), show);
    }
}

#[test]
fn creates_a_task_from_stdin_and_lists_it() {
    let repo = Repo::demo();
    let title = "Ć".repeat(75);
    let mut child = repo
        .command(&[
            "new",
            "--title",
            &title,
            "--priority",
            "high",
            "--assignee",
            "@anna",
            "--assignee",
            "@review-bot",
            "--tag",
            "ui",
            "--tag",
            "testing",
            "--due",
            "2026-12-24",
            "--body-file",
            "-",
            "--json",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let body = "\n## Notes\r\n\r\n---\nEnd";
    child
        .stdin
        .take()
        .unwrap()
        .write_all(body.as_bytes())
        .unwrap();
    let created: Value = serde_json::from_str(&success(child.wait_with_output().unwrap())).unwrap();
    assert_eq!(created["id"], "TL-7");
    let path = created["path"].as_str().unwrap();
    let show = repo.json(&["show", "TL-7"]);
    assert_eq!(show["body"], body);
    assert_eq!(
        fs::read_to_string(repo.0.join(path)).unwrap(),
        format!(
            "---\ntype: task\nid: TL-7\ntitle: {title}\ntask_status: todo\nassignees: [\"@anna\", \"@review-bot\"]\npriority: high\ntags: [ui, testing]\ndue: 2026-12-24\ncreated: {}\n---\n{body}",
            show["created"].as_str().unwrap(),
        )
    );
    assert_eq!(ids(&repo.json(&["list", "--tag", "testing"])), ["TL-7"]);
    let table = repo.text(&["list", "--tag", "testing"]);
    assert!(table.trim_end().ends_with(&format!("{}…", "Ć".repeat(59))));
}

#[test]
fn moves_a_card_and_preserves_every_other_byte() {
    let repo = Repo::demo();
    let before = fs::read_to_string(repo.task(TL2)).unwrap();
    assert_eq!(
        repo.text(&["move", "2", "--status", "todo", "--top"]),
        "TL-2: status in-progress -> todo\n"
    );
    let after = fs::read_to_string(repo.task(TL2)).unwrap();
    let (_, tail) = after.split_once("\nrank: ").unwrap();
    let rank = tail.lines().next().unwrap();
    let updated = after
        .lines()
        .find(|line| line.starts_with("updated: "))
        .unwrap();
    assert_ne!(rank, "\"0|i00000\"");
    assert_eq!(
        after,
        before
            .replace("task_status: in-progress\n", "task_status: todo\n")
            .replace("rank: \"0|i00000\"\n", &format!("rank: {rank}\n"))
            .replace(
                "created: 2026-12-05\n",
                &format!("created: 2026-12-05\n{updated}\n")
            )
    );
    assert_eq!(
        ids(&repo.json(&["list", "--status", "todo"])),
        ["TL-2", "TL-3", "TL-5"]
    );
    assert_eq!(
        repo.json(&["move", "tl-2", "--status", "todo", "--before", "#5"]),
        json!({"id": "TL-2", "status": "todo", "previous_status": "todo"})
    );
    assert_eq!(
        ids(&repo.json(&["list", "--status", "todo"])),
        ["TL-3", "TL-2", "TL-5"]
    );
    repo.text(&["move", "TL-2", "--status", "todo", "--bottom"]);
    assert_eq!(
        ids(&repo.json(&["list", "--status", "todo"])),
        ["TL-3", "TL-5", "TL-2"]
    );
}

#[test]
fn edits_tags_priority_and_body_without_reformatting_the_file() {
    let repo = Repo::demo();
    let original = fs::read_to_string(repo.task(TL4)).unwrap();
    let body_path = repo.0.join("body.md");
    let body = "\n## Notes\n\nEdited body\n---\nNo trailing newline";
    fs::write(&body_path, body).unwrap();
    let edited = repo.json(&[
        "edit",
        "#4",
        "--no-priority",
        "--remove-tag",
        "performance",
        "--add-tag",
        "ui",
        "--add-tag",
        "tested",
        "--add-tag",
        " ui ",
        "--body-file",
        "body.md",
    ]);
    assert_eq!(edited["priority"], Value::Null);
    assert_eq!(edited["tags"], json!(["ui", "tested"]));
    assert_eq!(edited["body"], body);
    let (frontmatter, _) = original.split_once("\n---\n").unwrap();
    let expected = frontmatter
        .replace("\npriority: critical", "")
        .replace("  - performance", "  - ui\n  - tested");
    let updated = edited["updated"].as_str().unwrap();
    assert_eq!(
        fs::read_to_string(repo.task(TL4)).unwrap(),
        format!("{expected}\nupdated: \"{updated}\"\n---\n{body}")
    );
    assert_eq!(
        repo.text(&["edit", "TL-4", "--no-assignees", "--no-due"]),
        "TL-4: updated assignees, due\n"
    );
    assert_eq!(repo.text(&["edit", "TL-4"]), "TL-4: no changes\n");
    assert_eq!(
        repo.text(&["edit", "TL-4", "--add-tag", " ui "]),
        "TL-4: no changes\n"
    );
}

#[test]
fn archives_without_moving_or_reformatting_the_file() {
    let repo = Repo::demo();
    let original = fs::read_to_string(repo.task(TL2)).unwrap();
    assert_eq!(
        repo.json(&["archive", "#2"]),
        json!({"id": "TL-2", "archived": true})
    );
    let after = fs::read_to_string(repo.task(TL2)).unwrap();
    let updated = after
        .lines()
        .find(|line| line.starts_with("updated: "))
        .unwrap();
    assert_eq!(
        after,
        original.replace(
            "created: 2026-12-05\n",
            &format!("created: 2026-12-05\narchived: true\n{updated}\n")
        )
    );
    assert_eq!(ids(&repo.json(&["list"])), ["TL-3", "TL-5", "TL-4", "TL-1"]);
    assert_eq!(ids(&repo.json(&["list", "--archived"])), ["TL-2"]);
}

#[test]
fn restores_a_task_to_its_original_status() {
    let repo = Repo::demo();
    assert_eq!(repo.text(&["archive", "TL-3"]), "TL-3: archived\n");
    assert_eq!(ids(&repo.json(&["list", "--archived"])), ["TL-3"]);
    assert_eq!(repo.text(&["restore", "3"]), "TL-3: restored to todo\n");
    assert!(ids(&repo.json(&["list", "--archived"])).is_empty());
    assert_eq!(repo.json(&["show", "TL-3"])["status"], "todo");
    assert_eq!(repo.run(&["restore", "TL-3"]).status.code(), Some(1));
    repo.text(&["archive", "TL-3"]);
    assert_eq!(
        repo.json(&["restore", "tl-3"]),
        json!({"id": "TL-3", "status": "todo", "archived": false})
    );
}

#[test]
fn validates_the_demo_without_writing() {
    let repo = Repo::demo();
    let broken = fs::read_to_string(repo.task(TL6)).unwrap();
    let out = repo.run(&["validate", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let problems = json!([{"path": format!("{MAIN}/{TL6}"), "error": "unknown status `someday`"}]);
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({
            "ok": false, "tasks": 5, "problems": problems
        })
    );
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        format!("error: {MAIN}/{TL6}: unknown status `someday`\n")
    );
    assert_eq!(fs::read_to_string(repo.task(TL6)).unwrap(), broken);
    fs::remove_file(repo.task(TL6)).unwrap();
    assert_eq!(repo.text(&["validate"]), "ok: 5 tasks in 1 boards\n");
    assert_eq!(
        repo.json(&["validate"]),
        json!({"ok": true, "tasks": 5, "problems": []})
    );
}

#[test]
fn validates_across_boards_including_archived_tasks() {
    let repo = Repo::demo();
    let adopted = repo.0.join("notes");
    fs::create_dir(&adopted).unwrap();
    fs::write(
        adopted.join("duplicate.md"),
        fs::read_to_string(repo.task(TL2))
            .unwrap()
            .replace("@coder-bot", "@unknown")
            .replace("priority: high", "priority: unknown\narchived: true"),
    )
    .unwrap();
    let config = repo.0.join(".tasklode/config.yml");
    let mut text = fs::read_to_string(&config).unwrap();
    text.push_str("\n  - id: notes\n    path: notes\n");
    fs::write(config, text).unwrap();

    fs::write(
        adopted.join("distinct.md"),
        fs::read_to_string(repo.task(TL2))
            .unwrap()
            .replace("id: TL-2", "id: TL-7")
            .replace("priority: high", "priority: high\narchived: true"),
    )
    .unwrap();
    assert_eq!(
        ids(&repo.json(&["--board", "notes", "list", "--archived"])),
        ["TL-7"]
    );
    assert_eq!(repo.run(&["archive", "TL-2"]).status.code(), Some(1));
    let out = repo.run(&["validate", "--board", "main", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({
            "ok": false, "tasks": 7, "problems": [
                {"path": format!("{MAIN}/{TL2}"), "error": "duplicate ID TL-2"},
                {"path": format!("{MAIN}/{TL6}"), "error": "unknown status `someday`"},
                {"path": "notes/duplicate.md", "error": "duplicate ID TL-2"},
                {"path": "notes/duplicate.md", "error": "unknown priority `unknown`"},
                {"path": "notes/duplicate.md", "error": "unknown user `@unknown`"}
            ]
        })
    );
}

#[test]
fn stale_version_exits_three_without_overwriting() {
    let repo = Repo::demo();
    let show = repo.json(&["show", "TL-2"]);
    repo.text(&["edit", "TL-2", "--title", "Updated"]);
    let updated = fs::read_to_string(repo.task(TL2)).unwrap();
    let out = repo.run(&[
        "edit",
        "TL-2",
        "--version",
        show["version"].as_str().unwrap(),
        "--add-tag",
        "stale",
        "--json",
    ]);
    assert_eq!(out.status.code(), Some(3));
    assert!(out.stdout.is_empty());
    let error = String::from_utf8(out.stderr).unwrap();
    assert!(
        error.starts_with("error: ") && error.contains(TL2) && error.contains("changed on disk")
    );
    assert_eq!(error.lines().count(), 1);
    assert_eq!(fs::read_to_string(repo.task(TL2)).unwrap(), updated);
}

#[test]
fn discovers_root_and_reports_usage_and_unknown_ids() {
    let repo = Repo::demo();
    let out = repo
        .command(&["show", "TL-2", "--json"])
        .current_dir(repo.0.join(MAIN))
        .output()
        .unwrap();
    let show: Value = serde_json::from_str(&success(out)).unwrap();
    assert_eq!(show["id"], "TL-2");
    let out = Command::new(env!("CARGO_BIN_EXE_tasklode"))
        .current_dir(std::env::temp_dir())
        .args(["show", "TL-2", "--root"])
        .arg(&repo.0)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(serde_json::from_str::<Value>(&success(out)).unwrap(), show);

    for (args, code) in [
        (&["show", "TL-99", "--json"][..], 1),
        (
            &["move", "TL-2", "--status", "todo", "--top", "--bottom"],
            2,
        ),
        (&["edit", "TL-2", "--body", "text", "--body-file", "-"], 2),
        (
            &["edit", "TL-2", "--assignee", "@anna", "--no-assignees"],
            2,
        ),
        (&["edit", "TL-2", "--priority", "high", "--no-priority"], 2),
    ] {
        let out = repo.run(args);
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        assert!(out.stdout.is_empty());
        let error = String::from_utf8(out.stderr).unwrap();
        assert!(error.starts_with("error: "), "{error:?}");
        assert_eq!(error.lines().count(), 1);
    }
}

#[test]
fn rejects_unknown_and_ambiguous_id_arguments() {
    let repo = Repo::demo();
    let original = fs::read_to_string(repo.task(TL2)).unwrap();
    fs::write(
        repo.task("tl-2-other.md"),
        original.replace("id: TL-2", "id: tl-2"),
    )
    .unwrap();
    for (args, input) in [
        (&["show", "2"][..], "2"),
        (&["edit", "#2", "--title", "Changed"], "#2"),
        (&["archive", "tL-2"], "tL-2"),
        (&["move", "3", "--status", "todo", "--before", "#99"], "#99"),
    ] {
        let out = repo.run(args);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stdout.is_empty());
        assert_eq!(
            String::from_utf8(out.stderr).unwrap(),
            format!("error: no task `{input}`\n")
        );
    }
    assert_eq!(fs::read_to_string(repo.task(TL2)).unwrap(), original);
}

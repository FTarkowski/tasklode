use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use tasklode_core::Config;

use serde_json::{Value, json};

const MAIN: &str = ".tasklode/boards/main";
const TL2: &str = "TL-2-login-form.md";
const TL4: &str = "TL-4-slow-search.md";
const TL6: &str = "TL-6-broken-file.md";

struct Repo(PathBuf);

impl Repo {
    fn empty() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("tasklode-cli-{}-{id}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn demo() -> Self {
        let repo = Self::empty();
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
        cmd.current_dir(&self.0)
            .env_remove("TASKLODE_BOARD")
            .args(args);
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

fn json_error(out: &Output, exit: i32, code: &str) -> String {
    assert_eq!(out.status.code(), Some(exit), "{out:?}");
    let value: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(value["error"]["code"], code);
    let message = value["error"]["message"].as_str().unwrap();
    assert!(!message.is_empty());
    message.to_owned()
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
fn config_name_sets_and_clears_only_the_project_name() {
    let repo = Repo::demo();
    let path = repo.0.join(".tasklode/config.yml");
    let before = fs::read_to_string(&path).unwrap();
    assert_eq!(repo.text(&["config", "name", "  North Garden  "]), "");
    assert_eq!(
        Config::load(&repo.0).unwrap().name.as_deref(),
        Some("North Garden")
    );
    for args in [
        vec!["config", "name"],
        vec!["config", "name", "Other", "--clear"],
        vec!["config", "name", "North\nGarden"],
    ] {
        assert!(!repo.run(&args).status.success());
    }
    assert_eq!(repo.text(&["config", "name", "--clear"]), "");
    assert_eq!(Config::load(&repo.0).unwrap().name, None);
    assert_eq!(fs::read_to_string(path).unwrap(), before);
}

#[test]
fn service_commands_use_the_user_list_without_a_terminal() {
    let temp = Repo::empty();
    let repo = Repo::demo();
    let command = |args: &[&str]| {
        let mut command = temp.command(args);
        command
            .env("HOME", &temp.0)
            .env("XDG_CONFIG_HOME", &temp.0)
            .env("XDG_STATE_HOME", &temp.0)
            .env("APPDATA", &temp.0)
            .env("LOCALAPPDATA", &temp.0)
            .stdin(Stdio::null());
        command
    };
    let list = || {
        serde_json::from_str::<Value>(&success(
            command(&["service", "list", "--json"]).output().unwrap(),
        ))
        .unwrap()
    };
    let root = repo.0.to_str().unwrap();
    assert_eq!(list(), json!([]));
    success(
        command(&["service", "add"])
            .current_dir(repo.0.join(MAIN))
            .output()
            .unwrap(),
    );
    success(command(&["service", "add", root]).output().unwrap());
    let repos = list();
    assert_eq!(repos.as_array().unwrap().len(), 1);
    assert_eq!(
        repos[0]["path"],
        repo.0.canonicalize().unwrap().to_string_lossy().as_ref()
    );
    let status: Value = serde_json::from_str(&success(
        command(&["service", "status", "--json"]).output().unwrap(),
    ))
    .unwrap();
    assert_eq!(status["installed"], false);
    assert_eq!(status["port"], 4280);
    assert_eq!(status["repositories"], repos);
    assert_eq!(status["warnings"], json!([]));
    fs::remove_file(repo.0.join(".tasklode/config.yml")).unwrap();
    let status: Value = serde_json::from_str(&success(
        command(&["service", "status", "--json"]).output().unwrap(),
    ))
    .unwrap();
    assert_eq!(
        status["warnings"][0]["message"],
        ".tasklode/config.yml is missing or inaccessible"
    );
    let stdout = success(command(&["service", "status"]).output().unwrap());
    assert!(stdout.contains("Warning:"));
    assert!(stdout.contains("tasklode service remove PATH"));
    fs::remove_dir_all(&repo.0).unwrap();
    success(command(&["service", "remove", root]).output().unwrap());
    assert_eq!(list(), json!([]));
}

#[cfg(target_os = "linux")]
#[test]
fn service_install_warns_when_no_repository_is_added() {
    use std::os::unix::fs::PermissionsExt;
    let temp = Repo::empty();
    let systemctl = temp.0.join("systemctl");
    fs::write(&systemctl, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&systemctl, fs::Permissions::from_mode(0o700)).unwrap();
    let output = temp
        .command(&["service", "install"])
        .env("XDG_CONFIG_HOME", &temp.0)
        .env("XDG_STATE_HOME", &temp.0)
        .env("PATH", &temp.0)
        .output()
        .unwrap();
    let warning = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("Login service installed"));
    assert!(warning.contains("No repository was added"));
    assert!(warning.contains("cd your-repo && tasklode service install"));
    assert!(warning.contains("tasklode service add PATH"));
    let registry = temp.0.join("tasklode/repos.json");
    assert!(!registry.exists());

    let repo = Repo::demo();
    success(
        temp.command(&["service", "add"])
            .arg(&repo.0)
            .env("XDG_CONFIG_HOME", &temp.0)
            .output()
            .unwrap(),
    );
    let contents = fs::read(&registry).unwrap();
    let uninstall = success(
        temp.command(&["service", "uninstall"])
            .env("XDG_CONFIG_HOME", &temp.0)
            .env("PATH", &temp.0)
            .stdin(Stdio::null())
            .output()
            .unwrap(),
    );
    assert!(uninstall.contains("The repository list was kept"));
    assert!(uninstall.contains("tasklode service remove PATH"));
    assert_eq!(fs::read(registry).unwrap(), contents);
}

#[test]
fn serve_all_prints_the_url_without_a_terminal_or_repository() {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::time::Duration;

    let temp = Repo::empty();
    let mut command = temp.command(&["serve", "--all", "--port", "0", "--json"]);
    command
        .env("HOME", &temp.0)
        .env("XDG_CONFIG_HOME", &temp.0)
        .env("APPDATA", &temp.0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        let opener = temp.0.join("xdg-open");
        fs::write(&opener, "#!/bin/sh\ntouch browser-opened\n").unwrap();
        fs::set_permissions(opener, fs::Permissions::from_mode(0o700)).unwrap();
        let path = std::env::join_paths(std::iter::once(temp.0.clone()).chain(
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
        ))
        .unwrap();
        command.env("PATH", path);
    }
    if let Err(error) = TcpListener::bind(("127.0.0.1", 0)) {
        assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
        let out = command.output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(json_error(&out, 1, "file").starts_with("serve: "));
        return;
    }
    let mut child = command.spawn().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(BufReader::new(stdout).lines().next());
    });
    let line = receive.recv_timeout(Duration::from_secs(10));
    let _ = child.kill();
    let output = child.wait_with_output().unwrap();
    let line = line
        .unwrap()
        .unwrap_or_else(|| panic!("missing server URL: {output:?}"))
        .unwrap();
    let announced: Value = serde_json::from_str(&line).unwrap();
    let port = announced["url"]
        .as_str()
        .unwrap()
        .strip_prefix("http://tasklode.localhost:")
        .unwrap()
        .strip_suffix('/')
        .unwrap();
    assert!(port.parse::<u16>().is_ok_and(|port| port > 0));
    assert!(output.stderr.is_empty(), "{output:?}");
    assert!(!temp.0.join("browser-opened").exists());
}

#[test]
fn selects_the_explicit_board_then_config_default_then_first_board() {
    let repo = Repo::demo();
    let config = repo.0.join(".tasklode/config.yml");
    let text = fs::read_to_string(&config).unwrap();
    let text = format!("{text}  - id: 42\n    path: notes\n");
    fs::create_dir(repo.0.join("notes")).unwrap();
    fs::write(
        repo.0.join("notes/TL-30.md"),
        "---\ntype: task\nid: TL-30\ntitle: Test board selection\ntask_status: todo\ncreated: 2000-01-01\n---\n",
    )
    .unwrap();

    fs::write(&config, &text).unwrap();
    let first_board = repo.json(&["list"]);
    assert!(ids(&first_board).contains(&"TL-2"));

    fs::write(&config, format!("{text}default_board: 42\n")).unwrap();
    assert_eq!(ids(&repo.json(&["list"])), ["TL-30"]);
    assert_eq!(repo.json(&["list", "--board", "main"]), first_board);
    assert_eq!(
        repo.run(&["list", "--board", "missing"]).status.code(),
        Some(1)
    );

    fs::write(&config, format!("{text}default_board: removed\n")).unwrap();
    assert_eq!(repo.json(&["list"]), first_board);
}

#[test]
fn adoption_previews_and_preserves_existing_bytes_and_ids() {
    let repo = Repo::empty();
    repo.text(&["init", "--board", r"docs\notes", "--prefix", "NOTE"]);
    let folder = repo.0.join("docs/notes");
    let config = repo.0.join(".tasklode/config.yml");
    let settings = fs::read_to_string(&config)
        .unwrap()
        .replace("docs/notes", r"docs\\notes\\");
    fs::write(&config, format!("{settings}fields:\n  status: column\n")).unwrap();
    let files = [
        (
            "a-note.md",
            "\u{feff}# Draft: version 2\r\n\r\nKeep this.  \nNo final newline",
        ),
        (
            "b-existing.md",
            "---\r\n# Keep this comment\r\nstatus: draft\r\ncustom: { nested: [a, b] }\r\nid: NOTE-8\r\n---\r\nAn existing body.",
        ),
        (
            "c-other.md",
            "---\ntype: article\ntitle: Leave alone\n---\n# A note\n",
        ),
        (
            "d-flow.md",
            "---\n{custom: [1, 2], title: Already named} # keep\n---\nBody\n",
        ),
        (
            "e-task.md",
            "---\ntype: task\nid: NOTE-12\ntitle: A valid task\ncolumn: todo\ncreated: 2000-01-01\n---\nExisting task\n",
        ),
    ];
    for (name, text) in files {
        fs::write(folder.join(name), text).unwrap();
    }
    fs::create_dir(folder.join("nested")).unwrap();
    fs::write(folder.join("nested/child.md"), "A nested note").unwrap();

    let dry = repo.json(&["adopt", r"docs/\\notes", "--dry-run", "--status", "review"]);
    assert_eq!(dry["dry_run"], true);
    assert_eq!(dry["changes"].as_array().unwrap().len(), 3);
    assert_eq!(dry["changes"][0]["added"][1], json!(["id", "NOTE-13"]));
    assert_eq!(
        dry["changes"][0]["added"][2],
        json!(["title", "Draft: version 2"])
    );
    assert_eq!(dry["skipped"][0]["path"], "docs/notes/c-other.md");
    for (name, text) in files {
        assert_eq!(fs::read_to_string(folder.join(name)).unwrap(), text);
    }

    let run = repo.json(&["adopt", r"docs\\notes\\", "--status", "review"]);
    assert_eq!(run["changes"], dry["changes"]);
    let note = fs::read_to_string(folder.join("a-note.md")).unwrap();
    assert!(note.starts_with("\u{feff}---\r\n"));
    assert!(note.ends_with(files[0].1.trim_start_matches('\u{feff}')));
    let edited = fs::read_to_string(folder.join("b-existing.md")).unwrap();
    let inserted = [
        "type: task\r\n",
        "title: b-existing\r\n",
        "column: review\r\n",
        &format!(
            "created: {}\r\n",
            dry["changes"][1]["added"][3][1].as_str().unwrap()
        ),
    ]
    .concat();
    assert_eq!(edited.replacen(&inserted, "", 1), files[1].1);
    assert_eq!(
        fs::read_to_string(folder.join("c-other.md")).unwrap(),
        files[2].1
    );
    assert!(
        fs::read_to_string(folder.join("d-flow.md"))
            .unwrap()
            .ends_with("custom: [1, 2], title: Already named} # keep\n---\nBody\n")
    );
    assert_eq!(
        fs::read_to_string(folder.join("e-task.md")).unwrap(),
        files[4].1
    );
    assert_eq!(
        fs::read_to_string(folder.join("nested/child.md")).unwrap(),
        "A nested note"
    );
    assert_eq!(repo.json(&["adopt", r"docs\\notes"])["changes"], json!([]));
    assert_eq!(
        fs::read_to_string(folder.join("b-existing.md")).unwrap(),
        edited
    );
    assert_eq!(repo.json(&["show", "#13"])["path"], "docs/notes/a-note.md");
    assert_eq!(
        repo.json(&["edit", "13", "--status", "done"])["status"],
        "done"
    );
    assert_eq!(
        repo.json(&["new", "--title", "A later task"])["id"],
        "NOTE-15"
    );
    let validation = repo.run(&["validate"]);
    assert!(validation.status.success());
    assert_eq!(validation.stdout, b"ok: 5 tasks in 1 boards\n");
    assert!(
        String::from_utf8_lossy(&validation.stderr)
            .starts_with("warning: .tasklode/task-ids.lock:")
    );
}

#[test]
fn adoption_reports_broken_yaml_and_keeps_existing_invalid_values() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let broken = "---\ntags: [broken\n---\nLeave this alone\n";
    let invalid = "---\ntype: task\nid: TL-20\ntask_status: missing\n---\nUnchanged\n";
    fs::write(repo.task("broken.md"), broken).unwrap();
    fs::write(repo.task("existing-id.md"), invalid).unwrap();
    fs::write(repo.task("plain.md"), "Another note").unwrap();
    let output = repo.run(&["adopt", MAIN, "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["problems"].as_array().unwrap().len(), 2);
    assert_eq!(report["changes"][0]["added"][1], json!(["id", "TL-21"]));
    assert_eq!(fs::read_to_string(repo.task("broken.md")).unwrap(), broken);
    assert_eq!(
        fs::read_to_string(repo.task("existing-id.md")).unwrap(),
        invalid
    );
    let missing = repo.run(&["adopt", "other"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("Settings → Board → Boards"));
}

#[test]
fn adoption_leaves_a_valid_task_alone_when_a_note_uses_its_id() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    repo.text(&["new", "--title", "An existing task"]);
    let note = "---\nid: TL-1\n---\nA conflicting note\n";
    fs::write(repo.task("note.md"), note).unwrap();
    let output = repo.run(&["adopt", MAIN, "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["problems"],
        json!([{
            "path": format!("{MAIN}/note.md"),
            "error": "duplicate ID TL-1",
        }])
    );
    assert_eq!(fs::read_to_string(repo.task("note.md")).unwrap(), note);
}

#[test]
fn initializes_defaults_and_refuses_to_replace_existing_config() {
    let repo = Repo::empty();
    let text = repo.text(&["init"]);
    for expected in [
        ".tasklode/config.yml",
        ".tasklode/users.yml",
        MAIN,
        "tasklode validate",
        "tasklode serve",
    ] {
        assert!(text.contains(expected), "{text}");
    }
    let config_file = repo.0.join(".tasklode/config.yml");
    let before = fs::read_to_string(&config_file).unwrap();
    assert!(before.starts_with("version: 1\n"));
    let config = tasklode_core::Config::load(&repo.0).unwrap();
    assert_eq!(config.id_prefix, "TL");
    assert_eq!(config.defaults.done_statuses, ["done"]);
    assert_eq!(
        config.defaults.priorities,
        ["critical", "high", "medium", "low"]
    );
    assert_eq!(
        config
            .defaults
            .statuses
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["todo", "in-progress", "review", "done"]
    );
    assert_eq!(config.boards.len(), 1);
    assert_eq!(config.boards[0].id, "main");
    assert_eq!(config.boards[0].path, Path::new(MAIN));
    assert!(repo.0.join(MAIN).is_dir());
    assert_eq!(
        fs::read(repo.0.join(".tasklode/users.yml")).unwrap(),
        b"users: []\n"
    );

    let out = repo.run(&["init", "--board", "other", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains(".tasklode/config.yml already exists"));
    assert_eq!(fs::read_to_string(config_file).unwrap(), before);
    assert!(!repo.0.join("other").exists());
}

#[test]
fn initializes_using_existing_notes_and_registry_in_place() {
    let repo = Repo::empty();
    let folder = "docs/notes # reference";
    let board = repo.0.join(folder);
    fs::create_dir_all(&board).unwrap();
    let notes: [(&str, &[u8]); 2] = [
        (
            "plain.md",
            b"\xef\xbb\xbf# A note\r\n\r\nNo trailing newline",
        ),
        (
            "reference.md",
            b"---\r\ntype: reference\r\n---\r\n# Reference\r\n",
        ),
    ];
    for (name, bytes) in notes {
        fs::write(board.join(name), bytes).unwrap();
    }
    fs::create_dir(repo.0.join(".tasklode")).unwrap();
    let users_path = repo.0.join(".tasklode/users.yml");
    let users = b"# Existing registry\r\nusers: []\r\n";
    fs::write(&users_path, users).unwrap();

    let root = repo.0.to_str().unwrap();
    let out = repo
        .command(&[
            "--root",
            root,
            "init",
            "--board",
            r"docs\\notes # reference\\",
            "--prefix",
            "DOC2",
            "--json",
        ])
        .current_dir(&board)
        .output()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&success(out)).unwrap(),
        json!({
            "board": folder,
            "created": [".tasklode/config.yml"],
            "next": ["tasklode validate", "tasklode serve"]
        })
    );
    let config = tasklode_core::Config::load(&repo.0).unwrap();
    assert!(
        fs::read_to_string(repo.0.join(".tasklode/config.yml"))
            .unwrap()
            .contains(folder)
    );
    assert_eq!(config.id_prefix, "DOC2");
    assert_eq!(config.boards[0].path, Path::new(folder));
    assert_eq!(fs::read(&users_path).unwrap(), users);
    assert_eq!(fs::read_dir(&board).unwrap().count(), notes.len());
    for (name, bytes) in notes {
        assert_eq!(fs::read(board.join(name)).unwrap(), bytes);
    }
    assert!(!repo.0.join(MAIN).exists());
    assert_eq!(repo.text(&["validate"]), "ok: 0 tasks in 1 boards\n");
}

#[test]
fn rejects_invalid_board_paths_before_creating_files() {
    let repo = Repo::empty();
    let absolute = repo.0.to_str().unwrap();
    for folder in [
        absolute,
        "../notes",
        "docs/../notes",
        ".tasklode/config.yml/nested",
        ".tasklode/users.tasklode-tmp",
        #[cfg(windows)]
        ".TASKLODE/USERS.YML",
    ] {
        let out = repo.run(&["init", "--board", folder]);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("board `main`"));
        assert!(!repo.0.join(".tasklode").exists());
    }
    let nested = "docs/todo";
    repo.text(&["init", "--board", nested]);
    assert!(repo.0.join(nested).is_dir());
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
    let details = repo.json(&["show", "TL-2"]);
    assert_eq!(
        list[2],
        json!({
            "id": "TL-2", "title": "Login form", "status": "in-progress",
            "path": format!("{MAIN}/{TL2}"), "assignees": ["@coder-bot"], "tags": ["ui", "auth"],
            "priority": "high", "due": "2026-12-18", "rank": "0|i00000", "updated": null,
            "version": details["version"], "blocked_by": [], "blocks": ["TL-3"],
            "next_steps": [], "previous_steps": [], "ready": true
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
fn list_aligns_unicode_fields_by_terminal_column() {
    let repo = Repo::empty();
    fs::create_dir_all(repo.0.join(MAIN)).unwrap();
    fs::write(
        repo.0.join(".tasklode/config.yml"),
        format!("statuses: [todo, 作業中🚀, done]\nboards: [{{id: main, path: {MAIN}}}]\n"),
    )
    .unwrap();
    for (title, status) in [
        ("Żółć", "todo"),
        ("東京駅", "作業中🚀"),
        ("e\u{301}👩‍💻❤️", "done"),
    ] {
        repo.text(&["new", "--title", title, "--status", status]);
    }

    assert_eq!(
        repo.text(&["list", "--fields", "title,status,id"]),
        "TITLE   STATUS    ID\n\
         Żółć    todo      TL-1\n\
         東京駅  作業中🚀  TL-2\n\
         e\u{301}👩‍💻❤️   done      TL-3\n"
    );
    assert!(repo.text(&["list"]).contains("作業中🚀  -"));
}

#[test]
fn list_keeps_whole_graphemes_before_the_ellipsis_and_full_titles_in_json() {
    let repo = board_repo();
    let prefix = "界".repeat(29);
    let title = format!("{prefix}👩‍💻abc");
    repo.text(&["new", "--title", &title]);
    let fields = ["list", "--fields", "title,id"];
    assert!(repo.text(&fields).ends_with(&format!("{prefix}…   TL-1\n")));
    assert!(repo.text(&["list"]).ends_with(&format!("{prefix}…\n")));
    assert_eq!(repo.json(&fields), json!([{"id": "TL-1", "title": title}]));
    assert_eq!(repo.json(&["list"])[0]["title"], title);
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
    assert_eq!(created["board"], "main");
    assert_eq!(created["title"], title);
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
fn moves_a_task_out_of_a_removed_column() {
    let repo = Repo::demo();
    // The demo keeps TL-6 in `someday`, which is not a column of the board.
    assert_eq!(
        repo.text(&["move", "6", "--status", "todo"]),
        "TL-6 [main] \"This file has an unknown status\": status someday -> todo\n"
    );
    assert_eq!(repo.json(&["show", "TL-6"])["status"], "todo");
}

#[test]
fn moves_a_card_and_preserves_every_other_byte() {
    let repo = Repo::demo();
    let before = fs::read_to_string(repo.task(TL2)).unwrap();
    assert_eq!(
        repo.text(&["move", "2", "--status", "todo", "--top"]),
        "TL-2 [main] \"Login form\": status in-progress -> todo\n"
    );
    let after = without_status_since(&fs::read_to_string(repo.task(TL2)).unwrap());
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
        json!({"id": "TL-2", "status": "todo", "previous_status": "todo", "board": "main", "title": "Login form"})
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
    assert_eq!(edited["board"], "main");
    assert_eq!(edited["title"], "Search is slow above 5000 items");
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
        "TL-4 [main] \"Search is slow above 5000 items\": updated assignees, due\n"
    );
    assert_eq!(
        repo.text(&["edit", "TL-4"]),
        "TL-4 [main] \"Search is slow above 5000 items\": no changes\n"
    );
    assert_eq!(
        repo.text(&["edit", "TL-4", "--add-tag", " ui "]),
        "TL-4 [main] \"Search is slow above 5000 items\": no changes\n"
    );
}

#[test]
fn archives_without_moving_or_reformatting_the_file() {
    let repo = Repo::demo();
    let original = fs::read_to_string(repo.task(TL2)).unwrap();
    assert_eq!(
        repo.json(&["archive", "#2"]),
        json!({"id": "TL-2", "archived": true, "board": "main", "title": "Login form"})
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
    assert_eq!(
        repo.text(&["archive", "TL-3"]),
        "TL-3 [main] \"Password reset by email\": archived\n"
    );
    assert_eq!(ids(&repo.json(&["list", "--archived"])), ["TL-3"]);
    assert_eq!(
        repo.text(&["restore", "3"]),
        "TL-3 [main] \"Password reset by email\": restored to todo\n"
    );
    assert!(ids(&repo.json(&["list", "--archived"])).is_empty());
    assert_eq!(repo.json(&["show", "TL-3"])["status"], "todo");
    assert_eq!(repo.run(&["restore", "TL-3"]).status.code(), Some(1));
    repo.text(&["archive", "TL-3"]);
    assert_eq!(
        repo.json(&["restore", "tl-3"]),
        json!({"id": "TL-3", "status": "todo", "archived": false, "board": "main", "title": "Password reset by email"})
    );
}

#[test]
fn validates_the_demo_without_writing() {
    let repo = Repo::demo();
    let broken = fs::read_to_string(repo.task(TL6)).unwrap();
    let out = repo.run(&["validate", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    json_error(&out, 1, "invalid");
    let problems = json!([{"path": format!("{MAIN}/{TL6}"), "error": "unknown status `someday`"}]);
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({
            "ok": false, "tasks": 5, "problems": problems
        })
    );
    assert_eq!(
        String::from_utf8(repo.run(&["validate"]).stderr).unwrap(),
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
fn lists_tasks_and_reports_only_broken_tasks_in_a_notes_folder() {
    let repo = Repo::empty();
    repo.text(&["init", "--board", "notes"]);
    for (name, text) in [
        ("plain.md", "# Plain note\n\ntype: task\n"),
        ("empty.md", "---\n---\n"),
        (
            "metadata.md",
            "---\ntitle: Note\nother: {type: task}\n---\n",
        ),
        ("reference.md", "---\ntype: reference\n---\n"),
        ("malformed-note.md", "---\ntype: note\nmeta: [\n---\n"),
        (
            "unclosed-note.md",
            "---\n\n# Starts with a horizontal rule\n",
        ),
        (
            "task.md",
            "---\n{type: task, id: TL-1, title: First, task_status: todo, created: 2026-12-10}\n---\n",
        ),
        ("broken-task.md", "---\ntype: task\n---\n"),
        (
            "malformed-task.md",
            "---\n\"type\": 'task' # explicit\nmeta: [\n---\n",
        ),
        ("unclosed-task.md", "---\ntype: task\n"),
    ] {
        fs::write(repo.0.join("notes").join(name), text).unwrap();
    }
    fs::write(repo.0.join("notes/legacy.md"), b"# Caf\xe9\n").unwrap();
    assert_eq!(ids(&repo.json(&["list"])), ["TL-1"]);
    let out = repo.run(&["validate", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let data: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(data["tasks"], 1);
    let problems = data["problems"].as_array().unwrap();
    let paths = problems
        .iter()
        .map(|p| p["path"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        paths,
        [
            "notes/broken-task.md",
            "notes/malformed-task.md",
            "notes/unclosed-task.md"
        ]
    );
    assert_eq!(problems[0]["error"], "missing `task_status`");
    assert_eq!(
        problems[2]["error"],
        "frontmatter has no closing '---' line"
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
    let out = repo.run(&["validate", "--board", "main", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({
            "ok": false, "tasks": 7, "problems": [
                {"path": format!("{MAIN}/{TL2}"), "error": "duplicate ID TL-2; Tasklode repairs duplicates automatically or with `tasklode renumber`"},
                {"path": format!("{MAIN}/{TL6}"), "error": "unknown status `someday`"},
                {"path": "notes/duplicate.md", "error": "duplicate ID TL-2; Tasklode repairs duplicates automatically or with `tasklode renumber`"},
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
    assert!(out.stdout.is_empty());
    let error = json_error(&out, 3, "conflict");
    assert!(error.contains(TL2) && error.contains("changed on disk"));
    assert_eq!(fs::read_to_string(repo.task(TL2)).unwrap(), updated);
}

#[test]
fn json_distinguishes_no_work() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let out = repo.run(&["next", "--json"]);
    assert!(out.stdout.is_empty());
    json_error(&out, 1, "no_work");
}

#[test]
fn json_reports_missing_tasks() {
    let out = Repo::demo().run(&["show", "TL-999", "--json"]);
    assert!(out.stdout.is_empty());
    assert!(json_error(&out, 1, "not_found").contains("TL-999"));
}

#[test]
fn json_reports_usage_errors_without_text_hints() {
    let out = Repo::empty().run(&["shwo", "--json"]);
    assert!(out.stdout.is_empty());
    json_error(&out, 2, "invalid");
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
        (&["show", "TL-99"][..], 1),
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

#[test]
fn selects_output_fields_and_extracts_the_exact_body() {
    let repo = Repo::demo();
    let projected = repo.json(&["list", "--fields", "id,title,status", "--status", "review"]);
    assert_eq!(
        projected,
        json!([{"id": "TL-4", "status": "review", "title": repo.json(&["show", "4"])["title"]}])
    );
    assert_eq!(
        repo.text(&["list", "--fields", "id,title,status"])
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>(),
        ["ID", "TITLE", "STATUS"]
    );
    assert_eq!(
        repo.json(&["show", "2", "--fields", "updated_by,title"]),
        json!({"title": "Login form", "updated_by": null})
    );
    assert_eq!(
        repo.text(&["show", "2", "--fields", "status,id"]),
        "status: in-progress\nid: TL-2\n"
    );

    let title = "Body output check";
    let created = repo.json(&["new", "--title", title, "--body", "A\r\n\r\nB  "]);
    let id = created["id"].as_str().unwrap();
    assert_eq!(repo.text(&["show", id, "--body-only"]), "A\r\n\r\nB  ");
    assert_eq!(repo.json(&["show", id, "--body-only"]), "A\r\n\r\nB  ");
    assert_eq!(
        repo.run(&["show", "2", "--body-only", "--fields", "id"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        repo.run(&["list", "--fields", "body"]).status.code(),
        Some(1)
    );
}

#[test]
fn next_uses_eligible_column_order_then_configured_priority_and_rank() {
    let repo = Repo::demo();
    let config = repo.0.join(".tasklode/config.yml");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        text.replace(
            "[critical, high, medium, low]",
            "[low, medium, high, critical]",
        ),
    )
    .unwrap();

    let new = |title: &str, priority: &str, assignee: &str| {
        repo.json(&[
            "new",
            "--title",
            title,
            "--status",
            "todo",
            "--priority",
            priority,
            "--assignee",
            assignee,
        ])["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let high = new("Rank first with high", "high", "@coder-bot");
    let low = new("Rank later with low", "low", "@coder-bot");
    let low_first = new("Rank first with low", "low", "@coder-bot");
    repo.text(&["move", &high, "--status", "todo", "--top"]);
    repo.text(&["move", &low_first, "--status", "todo", "--before", &low]);
    assert_eq!(
        repo.json(&["next", "--assignee", "@coder-bot"])["id"],
        low_first
    );
    assert_eq!(
        repo.json(&["next", "--status", "done", "review", "todo"])["id"],
        "TL-4"
    );
    assert_eq!(
        repo.json(&[
            "next",
            "--assignee",
            "@review-bot",
            "--status",
            "todo",
            "--status",
            "review"
        ])["id"],
        "TL-4"
    );
    repo.text(&["archive", &low_first]);
    assert_eq!(repo.json(&["next", "--assignee", "@coder-bot"])["id"], low);
    assert!(
        repo.text(&["next", "--status", "review"])
            .starts_with("ID: TL-4\n")
    );
    assert_eq!(
        repo.json(&["next", "--status", "review", "--fields", "id,priority"]),
        repo.json(&["show", "TL-4", "--fields", "id,priority"])
    );
    assert_eq!(
        repo.run(&["next", "--fields", "wrong"]).status.code(),
        Some(1)
    );
    let none = repo.run(&["next", "--status", "done"]);
    assert_eq!(none.status.code(), Some(1));
    assert_eq!(none.stderr, b"error: no task\n");
    assert!(none.stdout.is_empty());
}

#[test]
fn agent_queue_config_controls_next_and_handoff_with_flag_overrides() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    repo.text(&["user", "add", "@jo", "--kind", "agent"]);
    repo.text(&["new", "--title", "Review the outline", "--status", "review"]);
    repo.text(&["new", "--title", "Write the outline", "--status", "todo"]);
    repo.text(&["new", "--title", "Completed outline", "--status", "done"]);
    let config = repo.0.join(".tasklode/config.yml");
    let original = fs::read_to_string(&config).unwrap();
    assert_eq!(repo.json(&["next"])["id"], "TL-2");

    fs::write(&config, format!(
        "{original}next:\n  columns: [done, in-progress, review, todo]\nhandoff:\n  status: todo\n"
    )).unwrap();
    assert_eq!(repo.json(&["next"])["id"], "TL-1");
    assert_eq!(repo.json(&["next", "--status", "todo"])["id"], "TL-2");
    let claimed = repo.json(&["next", "--claim", "--as", "@jo"]);
    assert_eq!(claimed["id"], "TL-1");
    assert_eq!(claimed["status"], "in-progress");
    assert_eq!(claimed["assignees"], json!(["@jo"]));

    let handed_off = repo.json(&[
        "handoff",
        "1",
        "--as",
        "@jo",
        "--done",
        "Reviewed the outline",
    ]);
    assert_eq!(handed_off["status"], "todo");
    let overridden = repo.json(&[
        "handoff",
        "1",
        "--as",
        "@jo",
        "--done",
        "Prepared for review",
        "--status",
        "review",
    ]);
    assert_eq!(overridden["status"], "review");

    fs::write(&config, format!("{original}next: {{columns: []}}\n")).unwrap();
    assert_eq!(repo.run(&["next"]).stderr, b"error: no task\n");
    assert_eq!(repo.json(&["next", "--status", "todo"])["id"], "TL-2");
    assert_eq!(
        repo.json(&["claim", "2", "--as", "@jo"])["status"],
        "in-progress"
    );

    fs::write(&config, original).unwrap();
    assert_eq!(repo.run(&["next"]).stderr, b"error: no task\n");
    let fallback = repo.json(&["handoff", "2", "--as", "@jo", "--done", "Outline drafted"]);
    assert_eq!(fallback["status"], "review");
}

#[test]
fn edits_board_settings_without_rewriting_unrelated_yaml() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let path = repo.0.join(".tasklode/config.yml");
    let before = format!(
        "{}extra: 'keep' # comment\n",
        fs::read_to_string(&path).unwrap()
    );
    fs::write(&path, &before).unwrap();
    let original = repo.json(&["new", "--title", "Example in todo"]);
    let original_path = repo.0.join(original["path"].as_str().unwrap());
    let task = fs::read(&original_path).unwrap();

    for statuses in [&["unknown"][..], &["todo", "todo"][..]] {
        let args = ["config", "done-statuses"]
            .into_iter()
            .chain(statuses.iter().copied())
            .collect::<Vec<_>>();
        assert_eq!(repo.run(&args).status.code(), Some(1));
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }

    repo.text(&["config", "id-prefix", "NOTE"]);
    repo.text(&["config", "done-statuses", "todo", "done"]);
    let expected = before
        .replace("id_prefix: TL", "id_prefix: NOTE")
        .replace("done_statuses: [done]", "done_statuses: [todo, done]");
    assert_eq!(fs::read_to_string(&path).unwrap(), expected);
    assert_eq!(fs::read(&original_path).unwrap(), task);
    assert_eq!(
        repo.json(&[
            "new",
            "--title",
            "Example in progress",
            "--status",
            "in-progress"
        ])["id"],
        "NOTE-2"
    );
    assert_eq!(repo.json(&["next"])["id"], "NOTE-2");

    repo.text(&["config", "done-statuses"]);
    assert_eq!(repo.json(&["next"])["id"], "TL-1");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        expected.replace("[todo, done]", "[]")
    );
}

#[test]
fn creates_and_edits_area_assignments_through_the_cli() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let config = repo.0.join(".tasklode/config.yml");
    let settings = fs::read_to_string(&config).unwrap();
    fs::write(&config, format!("{settings}areas: [Platform, Website]\n")).unwrap();
    let body = "\nExample body with trailing spaces  ";
    let created = repo.json(&[
        "new", "--title", "Example", "--area", "Platform", "--body", body,
    ]);
    let path = repo.0.join(created["path"].as_str().unwrap());
    assert_eq!(repo.json(&["show", "1"])["area"], "Platform");
    let before = fs::read_to_string(&path)
        .unwrap()
        .replace("\ntask_area:", "\ncustom: [yes, no] # keep\ntask_area:");
    fs::write(&path, &before).unwrap();
    assert_eq!(
        repo.run(&["edit", "1", "--area", "Missing"]).status.code(),
        Some(1)
    );
    assert_eq!(
        repo.run(&["edit", "1", "--area", "Platform", "--no-area"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), before);

    assert_eq!(
        repo.text(&["edit", "1", "--area", "Website"]),
        "TL-1 [main] \"Example\": updated area\n"
    );
    let edited = repo.json(&["show", "1"]);
    assert_eq!(edited["area"], "Website");
    let expected = before.replace("task_area: Platform", "task_area: Website");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        expected.replace(
            "\n---\n",
            &format!(
                "\nupdated: \"{}\"\n---\n",
                edited["updated"].as_str().unwrap()
            )
        )
    );

    let cleared = repo.json(&["edit", "1", "--no-area"]);
    assert_eq!(cleared["area"], Value::Null);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        expected.replace("task_area: Website\n", "").replace(
            "\n---\n",
            &format!(
                "\nupdated: \"{}\"\n---\n",
                cleared["updated"].as_str().unwrap()
            )
        )
    );
}

#[test]
fn manages_ordered_priorities_through_the_cli() {
    let repo = Repo::demo();
    repo.text(&[
        "priority",
        "add",
        "urgent",
        "--color",
        "#aabbcc",
        "--animate",
        "true",
    ]);
    assert_eq!(
        repo.json(&["priority", "list"])[4],
        json!({"name":"urgent","color":"#aabbcc","animate":true})
    );
    repo.text(&["priority", "move", "urgent", "up"]);
    assert_eq!(repo.json(&["priority", "list"])[3]["name"], "urgent");

    let new = repo.json(&["new", "--title", "Urgent example", "--priority", "urgent"]);
    let id = new["id"].as_str().unwrap();
    repo.text(&["priority", "rename", "urgent", "important"]);
    assert_eq!(repo.json(&["show", id])["priority"], "important");
    assert_eq!(
        repo.json(&["priority", "list"])[3],
        json!({"name":"important","color":"#aabbcc","animate":true})
    );
    repo.text(&[
        "priority",
        "rename",
        "important",
        "important",
        "--animate",
        "false",
    ]);
    assert_eq!(repo.json(&["priority", "list"])[3]["animate"], false);
    let path = repo.0.join(new["path"].as_str().unwrap());
    let before = fs::read(&path).unwrap();
    repo.text(&[
        "priority",
        "rename",
        "important",
        "important",
        "--clear-animation",
    ]);
    assert_eq!(
        repo.json(&["priority", "list"])[3],
        json!({"name":"important","color":"#aabbcc","animate":null})
    );
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(
        repo.run(&["priority", "remove", "important"]).status.code(),
        Some(1)
    );
    repo.text(&["priority", "remove", "important", "--clear"]);
    assert!(repo.json(&["show", id])["priority"].is_null());
}

#[test]
fn attributes_task_writes_and_notes_without_reformatting_the_file() {
    let repo = Repo::demo();
    let path = repo.task(TL2);
    let initial = fs::read_to_string(&path).unwrap().replace('\n', "\r\n");
    fs::write(&path, &initial).unwrap();
    let declined = repo.run(&["--as", "@unknown", "edit", "2", "--title", "Changed"]);
    assert_eq!(declined.status.code(), Some(1));
    let error = String::from_utf8(declined.stderr).unwrap();
    assert!(error.contains("tasklode user add @unknown --kind agent"));
    assert!(error.contains("tasklode user add @unknown --kind human"));
    assert_eq!(fs::read_to_string(&path).unwrap(), initial);

    let task = repo.json(&[
        "edit",
        "2",
        "--title",
        "Edited login form",
        "--as",
        "@coder-bot",
    ]);
    let updated = task["updated"].as_str().unwrap();
    assert_eq!(task["updated_by"], "@coder-bot");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        initial
            .replace("title: Login form", "title: Edited login form")
            .replacen(
                "\r\n---\r\n",
                &format!("\r\nupdated: \"{updated}\"\r\nupdated_by: \"@coder-bot\"\r\n---\r\n"),
                1
            )
    );

    let refused = repo.run(&[
        "note",
        "2",
        "Note",
        "--as",
        "@anna",
        "--author",
        "@coder-bot",
    ]);
    assert_eq!(refused.status.code(), Some(1));
    let before_note = fs::read_to_string(&path).unwrap();
    let note = repo.json(&["--as", "@anna", "note", "#2", "Note"]);
    let note_at = note["updated"].as_str().unwrap();
    let old_body = task["body"].as_str().unwrap();
    let new_body = format!("{}- {} @anna: Note\r\n", old_body, &note_at[..10]);
    assert_eq!(note["body"], new_body);
    assert_eq!(note["board"], "main");
    assert_eq!(note["title"], "Edited login form");
    let after_note = before_note
        .strip_suffix(old_body)
        .unwrap()
        .replace(
            &format!("updated: \"{updated}\""),
            &format!("updated: \"{note_at}\""),
        )
        .replace("updated_by: \"@coder-bot\"", "updated_by: \"@anna\"")
        + &new_body;
    assert_eq!(fs::read_to_string(&path).unwrap(), after_note);

    let created = repo.json(&["new", "--title", "Attributed creation", "--as", "@anna"]);
    let id = created["id"].as_str().unwrap();
    let file = repo.0.join(created["path"].as_str().unwrap());
    assert_eq!(repo.json(&["show", id])["updated_by"], "@anna");
    let initial = fs::read_to_string(&file).unwrap();
    repo.text(&["move", id, "--status", "in-progress", "--as", "@coder-bot"]);
    let moved = fs::read_to_string(&file).unwrap();
    assert!(
        moved.contains("task_status: in-progress\n")
            && moved.contains("updated_by: \"@coder-bot\"\n")
    );
    assert!(initial.ends_with("---\n") && moved.ends_with("---\n"));
    repo.text(&["archive", id, "--as", "@anna"]);
    let archived = fs::read_to_string(&file).unwrap();
    assert!(archived.contains("archived: true\n") && archived.contains("updated_by: \"@anna\"\n"));
    repo.text(&["restore", id, "--as", "@coder-bot"]);
    let restored = fs::read_to_string(file).unwrap();
    assert!(!restored.contains("archived:") && restored.contains("updated_by: \"@coder-bot\"\n"));
}

#[test]
fn manages_people_through_the_cli() {
    let repo = Repo::demo();
    let added = repo.run(&[
        "user",
        "add",
        "@sample",
        "--kind",
        "agent",
        "--name",
        "Sample",
        "--email",
        "sample@example.invalid",
        "--github",
        "octo-sample",
        "--gitlab",
        "lab.sample",
        "--json",
    ]);
    assert!(added.status.success(), "{added:?}");
    assert_eq!(
        serde_json::from_slice::<Value>(&added.stdout).unwrap(),
        json!({"id": "@sample"})
    );
    assert!(
        String::from_utf8_lossy(&added.stderr)
            .contains("visible to everyone who can read the repository")
    );
    let users_path = repo.0.join(".tasklode/users.yml");
    let before = fs::read_to_string(&users_path).unwrap();
    assert!(before.contains("github: octo-sample\n") && before.contains("gitlab: lab.sample\n"));
    let edited = repo.run(&[
        "user",
        "edit",
        "@sample",
        "--email",
        "other@example.invalid",
    ]);
    assert!(edited.status.success(), "{edited:?}");
    assert!(String::from_utf8_lossy(&edited.stderr).contains("GitHub or GitLab noreply"));
    assert_eq!(
        fs::read_to_string(&users_path).unwrap(),
        before.replace("sample@example.invalid", "other@example.invalid")
    );
    repo.text(&[
        "user",
        "edit",
        "@sample",
        "--kind",
        "human",
        "--no-name",
        "--no-email",
        "--no-github",
        "--no-gitlab",
    ]);
    repo.text(&["edit", "2", "--assignee", "@sample"]);
    repo.text(&["user", "rename", "@sample", "@changed"]);
    assert_eq!(repo.json(&["show", "2"])["assignees"], json!(["@changed"]));
    let people = repo.json(&["user", "list"]);
    assert!(
        people
            .as_array()
            .unwrap()
            .contains(&json!({"id": "@changed", "kind": "human", "name": null, "task_count": 1}))
    );
    assert_eq!(
        repo.run(&["user", "remove", "@changed"]).status.code(),
        Some(1)
    );
    repo.text(&["--as", "@anna", "user", "remove", "@changed", "--clear"]);
    let task = repo.json(&["show", "2"]);
    assert_eq!(task["assignees"], json!([]));
    assert_eq!(task["updated_by"], "@anna");
}

#[test]
fn imports_local_git_authors_with_a_read_only_preview_and_email_choices() {
    let repo = Repo::empty();
    let git = |args: &[&str], name: &str, email: &str| {
        let out = Command::new("git")
            .current_dir(&repo.0)
            .args(args)
            .env("GIT_AUTHOR_NAME", name)
            .env("GIT_AUTHOR_EMAIL", email)
            .env("GIT_COMMITTER_NAME", "Sample Committer")
            .env("GIT_COMMITTER_EMAIL", "committer@example.invalid")
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    git(&["init"], "", "");
    fs::create_dir(repo.0.join(".tasklode")).unwrap();
    let registry = repo.0.join(".tasklode/users.yml");
    let empty = repo.run(&["user", "import", "--from-git", "--dry-run", "--json"]);
    assert!(empty.status.success(), "{empty:?}");
    assert_eq!(
        serde_json::from_slice::<Value>(&empty.stdout).unwrap(),
        json!([])
    );
    assert!(!registry.exists());
    let tree = git(&["mktree"], "", "");
    let mut parent: Option<String> = None;
    for (name, email) in [
        ("Existing", "existing@example.invalid"),
        ("Alias", "LOCAL@example.invalid"),
        ("Sam Author", "local@example.invalid"),
        ("Sam Author", "local@example.invalid"),
        ("Sam Author", "12345+octo-sam@users.noreply.github.com"),
        ("Lab Author", "456-lab@users.noreply.gitlab.com"),
    ] {
        let mut args = vec![
            "-c",
            "commit.gpgSign=false",
            "commit-tree",
            &tree,
            "-m",
            "Sample",
        ];
        if let Some(ref id) = parent {
            args.extend(["-p", id]);
        }
        parent = Some(git(&args, name, email));
    }
    fs::write(repo.0.join(".git/HEAD"), format!("{}\n", parent.unwrap())).unwrap();
    let original = "# keep\r\nusers:\r\n  - id: '@sam-author'\r\n    role: owner # keep\r\n    kind: human\r\n    email: Existing@example.invalid\r\ncustom: true\r\n";
    fs::write(&registry, original).unwrap();

    let preview = repo.run(&["user", "import", "--from-git", "--dry-run", "--json"]);
    assert!(preview.status.success(), "{preview:?}");
    assert!(String::from_utf8_lossy(&preview.stderr).contains("GitHub or GitLab noreply"));
    let candidates: Vec<Value> = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(candidates.len(), 3);
    assert_eq!(
        candidates[0],
        json!({
            "id": "@sam-author-2", "name": "Sam Author", "kind": "human",
            "email": "local@example.invalid", "noreply": false, "keep_email": false
        })
    );
    let github = candidates
        .iter()
        .find(|row| row["github"] == "octo-sam")
        .unwrap();
    assert_eq!(github["id"], "@sam-author-3");
    assert_eq!(github["keep_email"], true);
    assert!(
        candidates
            .iter()
            .any(|row| row["id"] == "@lab-author" && row["keep_email"] == true)
    );
    assert_eq!(fs::read_to_string(&registry).unwrap(), original);

    let imported = repo.run(&["user", "import", "--from-git", "--json"]);
    assert!(imported.status.success(), "{imported:?}");
    assert!(
        String::from_utf8_lossy(&imported.stderr)
            .contains("Omitting personal email for @sam-author-2")
    );
    let updated = fs::read_to_string(&registry).unwrap();
    let (beginning, end) = original.split_once("custom: true").unwrap();
    assert!(updated.starts_with(beginning) && updated.ends_with(&format!("custom: true{end}")));
    assert!(updated.contains("email: \"12345+octo-sam@users.noreply.github.com\"\r\n"));
    assert!(updated.contains("email: \"456-lab@users.noreply.gitlab.com\"\r\n"));
    assert!(!updated.contains("local@example.invalid"));

    fs::write(&registry, "# keep\nusers: [] # managed\ncustom: true\n").unwrap();
    let imported = repo.run(&["user", "import", "--from-git", "--no-emails"]);
    assert!(imported.status.success(), "{imported:?}");
    let updated = fs::read_to_string(&registry).unwrap();
    assert!(!updated.contains("email:"));
    assert!(updated.starts_with("# keep\nusers:  # managed\n"));
    assert!(updated.ends_with("custom: true\n"));
    assert!(updated.contains("github: octo-sam\n"));
}

#[test]
fn attributed_move_rolls_back_rank_repairs_if_its_write_is_blocked() {
    let repo = Repo::demo();
    let todo = repo.task("TL-3-password-reset.md");
    let other = repo.task("TL-5-dark-mode.md");
    let moved = repo.task(TL2);
    let task_paths = [&todo, &other, &moved];
    let original = task_paths.map(|path| fs::read_to_string(path).unwrap());
    let blocked = moved.with_extension("tasklode-tmp");
    fs::write(&blocked, "simulated conflict").unwrap();

    let args = ["move", "2", "--status", "todo", "--top", "--as", "@anna"];
    assert_eq!(repo.run(&args).status.code(), Some(1));
    assert_eq!(
        task_paths.map(|path| fs::read_to_string(path).unwrap()),
        original
    );
    fs::remove_file(blocked).unwrap();
    repo.text(&args);
    let updated = repo.json(&["show", "2"])["updated"]
        .as_str()
        .unwrap()
        .to_owned();
    for (path, old) in task_paths.into_iter().zip(original) {
        let new = fs::read_to_string(path).unwrap();
        let card = tasklode_core::TaskFile::parse(&new).unwrap();
        let old = tasklode_core::TaskFile::parse(&old).unwrap();
        let edit_keys = [
            "rank:",
            "updated:",
            "updated_by:",
            "task_status:",
            "status_since:",
        ];
        let unedited = |text: &str| {
            text.lines()
                .filter(|line| !edit_keys.iter().any(|key| line.starts_with(key)))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(unedited(card.frontmatter()), unedited(old.frontmatter()));
        assert_eq!(card.body(), old.body());
        assert!(
            card.frontmatter()
                .contains(&format!("updated: \"{updated}\"\nupdated_by: \"@anna\"\n"))
        );
    }
}

#[test]
fn mapped_tasks_keep_their_keys_and_other_bytes() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    repo.text(&["user", "add", "@sam", "--kind", "agent"]);
    let config = repo.0.join(".tasklode/config.yml");
    let settings = fs::read_to_string(&config).unwrap();
    fs::write(&config, format!(
        "{settings}areas: [Website]\nfields: {{status: state, title: summary, created: opened, assignees: owner, priority: urgency, tags: labels, due: deadline, area: project}}\n"
    )).unwrap();
    let original = "---\r\ntype: task\r\nid: TL-1\r\nsummary: Draft\r\nstate: todo\r\nowner: [\"@sam\"]\r\nurgency: high\r\nlabels: [docs]\r\ndeadline: 2026-01-03\r\nproject: Website\r\nopened: 2026-01-01\r\ncustom: { nested: [a, b] } # keep\r\n---\r\nBody with spaces  \nAnother line";
    let path = repo.task("item.md");
    fs::write(&path, original).unwrap();

    let shown = repo.json(&["show", "1"]);
    for (field, value) in [
        ("title", json!("Draft")),
        ("created", json!("2026-01-01")),
        ("status", json!("todo")),
        ("area", json!("Website")),
        ("assignees", json!(["@sam"])),
        ("priority", json!("high")),
        ("tags", json!(["docs"])),
        ("due", json!("2026-01-03")),
    ] {
        assert_eq!(shown[field], value, "{field}");
    }
    assert_eq!(
        repo.json(&["list", "--assignee", "@sam"])[0]["title"],
        "Draft"
    );

    repo.text(&["priority", "rename", "high", "urgent"]);
    let renamed = original.replace("urgency: high", "urgency: urgent");
    assert_eq!(fs::read_to_string(&path).unwrap(), renamed);

    repo.text(&[
        "edit",
        "1",
        "--title",
        "Ready",
        "--status",
        "review",
        "--no-assignees",
        "--add-tag",
        "tested",
    ]);
    let changed = without_status_since(&fs::read_to_string(&path).unwrap());
    let timestamp = changed
        .lines()
        .find(|line| line.starts_with("updated: "))
        .unwrap();
    let expected = renamed
        .replace("summary: Draft", "summary: Ready")
        .replace("state: todo", "state: review")
        .replace("owner: [\"@sam\"]", "owner: []")
        .replace("labels: [docs]", "labels: [docs, tested]")
        .replace("\r\n---\r\n", &format!("\r\n{timestamp}\r\n---\r\n"));
    assert_eq!(changed, expected);

    let new = repo.json(&["new", "--title", "Mapped task", "--assignee", "@sam"]);
    let written = fs::read_to_string(repo.0.join(new["path"].as_str().unwrap())).unwrap();
    assert!(written.contains("\nsummary: Mapped task\nstate: todo\nowner: [\"@sam\"]\nopened: "));
}

#[test]
fn import_gfm_previews_reports_and_keeps_source_intact() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    repo.text(&["user", "add", "@sam", "--kind", "agent"]);
    let config = repo.0.join(".tasklode/config.yml");
    let settings = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        format!("{settings}areas: [Website]\nfields: {{assignees: owner, status: state}}\n"),
    )
    .unwrap();
    let src = b"## Website\r\n- [ ] Draft @sam due:2026-01-03\r\n  Body line\r\n    nested  \r\n- [x] Publish 2026-01-04\r\n## Docs\r\n- [ ] Explain @guest\r\n- [ ] Draft\r\nUnmapped line\r\n";
    let file = repo.0.join("list.md");
    fs::write(&file, src).unwrap();

    let run = |dry| {
        let mut cmd = repo.command(&[
            "import", "list.md", "--format", "gfm", "--as", "@sam", "--json",
        ]);
        if dry {
            cmd.arg("--dry-run");
        }
        let out = cmd.output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        json_error(&out, 1, "invalid");
        assert_eq!(fs::read(&file).unwrap(), src);
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let preview = run(true);
    assert_eq!(preview["columns"], json!({ "todo": 2, "done": 1 }));
    assert_eq!(preview["created"], json!([]));
    assert_eq!(preview["skipped"][0]["line"], 8);
    assert_eq!(preview["problems"][0]["line"], 9);
    assert_eq!(fs::read_dir(repo.0.join(MAIN)).unwrap().count(), 0);

    let report = run(false);
    for field in ["columns", "skipped", "problems"] {
        assert_eq!(report[field], preview[field]);
    }
    let draft = repo.json(&["show", "1"]);
    assert_eq!(draft["assignees"], json!(["@sam"]));
    assert_eq!(draft["area"], "Website");
    assert_eq!(draft["due"], "2026-01-03");
    assert_eq!(draft["body"], "Body line\n  nested  \n");
    assert_eq!(draft["updated_by"], "@sam");
    assert_eq!(repo.json(&["show", "2"])["status"], "done");
    assert_eq!(repo.json(&["show", "3"])["tags"], json!(["Docs"]));

    repo.text(&["archive", "1"]);
    assert_eq!(run(false)["skipped"].as_array().unwrap().len(), 4);
    assert_eq!(fs::read_dir(repo.0.join(MAIN)).unwrap().count(), 3);
}

#[test]
fn import_reserves_each_number_even_when_a_row_cannot_be_written() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    fs::write(repo.0.join("tasks.csv"), "title\nDraft\nReview\nPublish\n").unwrap();
    let blocked = repo.task("TL-2-review.tasklode-tmp");
    fs::write(&blocked, "occupied").unwrap();
    let out = repo.run(&["import", "tasks.csv", "--format", "csv", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(ids(&report["created"]), ["TL-1", "TL-3"]);
    assert_eq!(report["columns"], json!({"todo": 2}));
    assert_eq!(report["problems"][0]["line"], 3);
    assert_eq!(fs::read_to_string(blocked).unwrap(), "occupied");
    assert_eq!(repo.json(&["show", "TL-3"])["title"], "Publish");
}

#[test]
fn import_csv_maps_quoted_rows_and_reports_unknown_columns_and_row_errors() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let src = "\u{feff}title,status,priority,tags,due,body,external\r\n\"Answer, please\",todo,high,\"docs;help\",2026-01-03,\"First \"\"quote\"\"\r\nsecond\",ignored\r\nBad,review\r\nFinish,done,,,,,\r\n";
    let file = repo.0.join("tasks.csv");
    fs::write(&file, src).unwrap();
    let out = repo.run(&[
        "import",
        "tasks.csv",
        "--format",
        "csv",
        "--status",
        "review",
        "--json",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["columns"], json!({"review": 2}));
    assert_eq!(report["unknown_columns"], json!(["external"]));
    assert_eq!(report["problems"][0]["line"], 4);
    let task = repo.json(&["show", "1"]);
    assert_eq!(task["title"], "Answer, please");
    assert_eq!(task["tags"], json!(["docs", "help"]));
    assert_eq!(
        task["body"],
        "First \"quote\"\r\nsecond\n\n<!-- imported: external: ignored -->"
    );
    assert_eq!(task["priority"], "high");
    assert_eq!(task["due"], "2026-01-03");
    assert_eq!(fs::read(&file).unwrap(), src.as_bytes());
}

#[test]
fn import_todotxt_maps_completion_priority_and_tags() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let src = "(A) 2026-01-01 Prepare +website @home due:2026-01-03\nx 2026-01-02 2026-01-01 Finish +website\n(B) File\n(C) Check\n";
    let file = repo.0.join("todo.txt");
    fs::write(&file, src).unwrap();
    let report = repo.json(&["import", "todo.txt", "--format", "todotxt"]);
    assert_eq!(report["columns"], json!({"todo": 3, "done": 1}));
    let task = repo.json(&["show", "1"]);
    assert_eq!(task["title"], "Prepare");
    assert_eq!(task["priority"], "critical");
    assert_eq!(task["tags"], json!(["website", "home"]));
    assert_eq!(task["due"], "2026-01-03");
    let done = repo.json(&["show", "2"]);
    assert_eq!(done["title"], "Finish");
    assert_eq!(done["status"], "done");
    assert_eq!(repo.json(&["show", "3"])["priority"], "high");
    assert_eq!(repo.json(&["show", "4"])["priority"], "medium");
    assert_eq!(fs::read(&file).unwrap(), src.as_bytes());
}

#[test]
fn import_yaml_accepts_lists_and_aliases_and_keeps_unmapped_values() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let config = repo.0.join(".tasklode/config.yml");
    let before = fs::read(&config).unwrap();
    let source = repo.0.join("backlog.yml");
    fs::write(
        &source,
        r#"- name: Water the north beds
  state: CLOSED
  priority: HIGH
  category: ' Garden '
  deadline: 2026-03-01
  description: Check the seedlings.
  link: docs/seedlings.md
  extra: {tray: 2, rows: [a, b]}
  checkbox: true
  empty: null
  title_alias: ""
  summary: Duplicate title
  marker: "text --> tail"
- summary: Assemble the trellis
  status: in-progress
  project: garden
  notes: Measure the frame.
  url: https://example.invalid/trellis
- title: Broken YAML entry
- details: No title here
"#,
    )
    .unwrap();
    let out = repo.run(&[
        "import",
        "backlog.yml",
        "--format",
        "yaml",
        "--dry-run",
        "--json",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["areas"], json!(["garden"]));
    assert_eq!(report["problems"][0]["line"], 20);
    assert_eq!(fs::read(&config).unwrap(), before);
    assert!(repo.json(&["list"]).as_array().unwrap().is_empty());

    let out = repo.run(&["import", "backlog.yml", "--format", "yaml"]);
    assert_eq!(out.status.code(), Some(1));
    let first = repo.json(&["show", "1"]);
    assert_eq!(first["title"], "Water the north beds");
    assert_eq!(first["status"], "done");
    assert_eq!(first["priority"], "high");
    assert_eq!(first["area"], "garden");
    assert_eq!(first["due"], "2026-03-01");
    let body = first["body"].as_str().unwrap();
    assert!(body.starts_with("Check the seedlings.\n\nDocs: docs/seedlings.md"));
    assert!(body.contains("<!-- imported:\nextra:"));
    assert!(body.contains("tray: 2"));
    assert!(body.contains("\ncheckbox: true\nmarker:"));
    assert!(body.contains("text --&gt; tail"));
    assert!(body.ends_with("\n-->"));
    for key in ["summary:", "state:", "priority:", "empty:", "title_alias:"] {
        assert!(!body.contains(key), "{body}");
    }
    assert_eq!(repo.json(&["show", "2"])["status"], "in-progress");
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains("areas: [garden]")
    );

    for (i, key) in ["items", "tasks", "todos", "entries"]
        .into_iter()
        .enumerate()
    {
        let text = format!(
            "{key}:\n  - title: Store seed tray {i}\n    state: completed\n    labels: [' Shed ', Outdoor, shed]\n    path: notes.md\n    priority: uncertain\n    due: someday\n"
        );
        fs::write(&source, &text).unwrap();
        let report = repo.json(&["import", "backlog.yml", "--format", "yaml"]);
        assert_eq!(report["columns"], json!({ "done": 1 }));
        let card = repo.json(&["show", &(4 + i).to_string()]);
        assert_eq!(card["area"], "shed");
        assert_eq!(card["tags"], json!(["shed", "outdoor"]));
        let body = card["body"].as_str().unwrap();
        assert!(body.starts_with("Docs: notes.md"));
        assert!(body.contains("priority: uncertain"));
        assert!(body.contains("due: someday"));
        assert_eq!(fs::read(&source).unwrap(), text.as_bytes());
    }
}

#[test]
fn import_csv_keeps_long_multiline_titles_and_bounds_diagnostics() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let prefix = "Fill the raised garden bed ".repeat(9);
    let first = format!("{prefix}with flowers\r\nthen water them");
    let second = format!("{prefix}with fresh herbs");
    let raw = "private-column-text ".repeat(15);
    fs::write(repo.0.join("tasks.csv"), format!(
        "title,area,body\r\n\"{first}\",  Garden  ,Original notes\r\n\"{second}\",garden,\r\nToo,many,columns,{raw}\r\n"
    )).unwrap();
    let out = repo.run(&["import", "tasks.csv", "--format", "csv"]);
    assert_eq!(out.status.code(), Some(1));
    let output = String::from_utf8(out.stdout).unwrap();
    let diagnostics = output
        .lines()
        .filter(|line| line.starts_with("Line "))
        .collect::<Vec<_>>();
    assert_eq!(diagnostics.len(), 3);
    assert!(diagnostics[2].starts_with("Line 5:"));
    assert!(diagnostics.iter().all(|line| line.chars().count() <= 80));
    assert!(!output.contains("private-column-text"));

    let card = repo.json(&["show", "1"]);
    let title = card["title"].as_str().unwrap();
    assert!(title.ends_with('…'));
    assert!(title.chars().count() <= 200);
    assert!(!title.contains(['\n', '\r']));
    let short = title.trim_end_matches('…');
    assert!(first.strip_prefix(short).unwrap().starts_with(' '));
    assert_eq!(card["body"], format!("{first}\n\nOriginal notes"));
    assert_eq!(card["area"], "garden");
    assert_eq!(repo.json(&["show", "2"])["body"], second);

    let out = repo.run(&["import", "tasks.csv", "--format", "csv", "--json"]);
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["skipped"].as_array().unwrap().len(), 2);
    assert!(report["created"].as_array().unwrap().is_empty());
}

#[test]
fn bare_setup_without_a_terminal_lists_only_the_top_five_and_writes_nothing() {
    let repo = Repo::empty();
    for dir in ["docs", "node_modules", "target", "dist", "vendor"] {
        fs::create_dir(repo.0.join(dir)).unwrap();
    }
    fs::write(
        repo.0.join(".gitignore"),
        "private.yml\ndocs/*-draft.yml\n!docs/tasks-wanted-draft.yml\n",
    )
    .unwrap();
    let yaml = "- title: Plant bulbs\n";
    for i in 0..6 {
        fs::write(repo.0.join(format!("docs/tasks{i}.yml")), yaml).unwrap();
    }
    for path in [
        "private.yml",
        "docs/hidden-draft.yml",
        "node_modules/TODO.yml",
        "target/TODO.yml",
        "dist/TODO.yml",
        "vendor/TODO.yml",
    ] {
        fs::write(repo.0.join(path), yaml.repeat(50)).unwrap();
    }
    fs::write(repo.0.join("docs/tasks-wanted-draft.yml"), yaml.repeat(20)).unwrap();
    fs::write(repo.0.join("docs/.gitignore"), "tasks[5].yml\n").unwrap();
    let out = repo.run(&["--no-open"]);
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(text.matches("1 entry (YAML)").count(), 4);
    assert_eq!(text.matches("20 entries (YAML)").count(), 1);
    assert!(text.contains("tasks-wanted-draft.yml"));
    for hidden in [
        "private.yml",
        "hidden-draft.yml",
        "node_modules",
        "target",
        "dist",
        "vendor",
        "tasks5.yml",
    ] {
        assert!(!text.contains(hidden), "{text}");
    }
    assert!(text.contains("Other path"));
    assert!(text.contains("Empty board"));
    assert!(text.contains("tasklode setup --yes"));
    assert!(!repo.0.join(".tasklode").exists());
}

fn run_wizard(repo: &Repo, board: &str, extra: &[&str]) -> String {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::time::Duration;

    let mut args = vec!["setup", "--yes", "--no-open"];
    args.extend_from_slice(extra);
    // The setup writes precede serving, so they can be exercised even where bind is forbidden.
    if let Err(error) = TcpListener::bind(("127.0.0.1", 0)) {
        assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
        let out = repo.run(&args);
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(
            String::from_utf8_lossy(&out.stderr).trim(),
            format!("error: serve: {error}")
        );
        return String::from_utf8(out.stdout).unwrap();
    }

    let mut child = repo
        .command(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut output = String::new();
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            output.push_str(&line);
            output.push('\n');
            if line.starts_with("Undo setup:") {
                break;
            }
        }
        let _ = send.send(output);
    });
    let result = receive.recv_timeout(Duration::from_secs(15));
    let _ = child.kill();
    let _ = child.wait();
    let output = result.expect("setup should print the board URL");
    let ending: Vec<_> = output.lines().rev().take(5).collect();
    assert_eq!(
        ending[..4],
        [
            "Undo setup: tasklode setup --undo",
            "  tasklode help              all commands",
            "  tasklode service install   keep it running after login",
            "Next steps:",
        ]
    );
    assert!(
        ending[4].starts_with("Board: http://tasklode.localhost:")
            && ending[4].ends_with(&format!("?board={board}")),
        "{output}"
    );
    output
}

#[test]
fn wizard_imports_thirty_yaml_tasks_and_undo_only_removes_generated_files() {
    let repo = Repo::empty();
    success(
        Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(&repo.0)
            .output()
            .unwrap(),
    );
    fs::create_dir_all(repo.0.join("docs/todo")).unwrap();
    fs::write(repo.0.join("docs/todo/keep.txt"), "Keep this folder.").unwrap();
    let source = repo.0.join("docs/TODO.yml");
    let mut yaml = String::from("\u{feff}items:\r\n");
    for i in 1..=30 {
        let state = if i <= 7 { "Closed" } else { "Open" };
        let area = if i % 2 == 0 { " GARDEN " } else { " Garage " };
        yaml.push_str(&format!(
            "  - summary: Check sample tray {i}\r\n    state: {state}\r\n    category: '{area}'\r\n"
        ));
    }
    fs::write(&source, &yaml).unwrap();
    let output = run_wizard(&repo, "todo", &["--no-mark-migrated"]);
    assert!(output.contains("30 entries (YAML)"));
    assert!(!output.contains("Add yourself?"));
    assert_eq!(
        fs::read_to_string(repo.0.join(".tasklode/users.yml")).unwrap(),
        "users: []\n"
    );
    assert!(output.contains("Create docs") && output.contains("todo-tasklode/ with 30 task files"));
    assert!(output.contains("New tasks by status: 23 todo, 7 done"));
    assert!(output.contains("Areas: garage, garden"));
    assert!(!output.contains("Git working tree has uncommitted changes"));
    for label in [
        "People:",
        "Agents:",
        "Shortened titles:",
        "Mark as migrated",
    ] {
        assert!(!output.contains(label), "{output}");
    }
    assert_eq!(fs::read(&source).unwrap(), yaml.as_bytes());
    assert_eq!(repo.text(&["validate"]).trim(), "ok: 30 tasks in 1 boards");
    assert_eq!(
        repo.json(&["list", "--status", "done"])
            .as_array()
            .unwrap()
            .len(),
        7
    );

    let manifest: Value =
        serde_json::from_slice(&fs::read(repo.0.join(".tasklode/setup-manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["files"].as_array().unwrap().len(), 32);
    let task = repo
        .0
        .join("docs/todo-tasklode/TL-1-check-sample-tray-1.md");
    let edited = "edited by the user";
    fs::write(&task, edited).unwrap();
    let out = repo.run(&["setup", "--undo"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--force"));
    assert!(repo.0.join(".tasklode/config.yml").is_file());
    assert_eq!(fs::read_to_string(&task).unwrap(), edited);

    repo.text(&["setup", "--undo", "--force"]);
    assert!(!repo.0.join(".tasklode").exists());
    assert!(!repo.0.join("docs/todo-tasklode").exists());
    assert_eq!(
        fs::read_to_string(repo.0.join("docs/todo/keep.txt")).unwrap(),
        "Keep this folder."
    );
    assert_eq!(fs::read(&source).unwrap(), yaml.as_bytes());
}

#[test]
fn wizard_previews_adopted_copies_and_restores_existing_config_exactly() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let config = repo.0.join(".tasklode/config.yml");
    let before = fs::read_to_string(&config).unwrap().replace('\n', "\r\n")
        + "# Keep these bytes.\r\ncustom: {palette: green}\r\n";
    fs::write(&config, &before).unwrap();
    fs::create_dir(repo.0.join("notes")).unwrap();
    let source = repo.0.join("notes/spring.md");
    let original = "---\r\ncustom: [early, late] # preserve\r\n---\r\n# Mulch spring flowers\r\n\r\nKeep some dry leaves.  ";
    fs::write(&source, original).unwrap();

    let preview = run_wizard(&repo, "notes-tasklode", &["--add"]);
    assert!(preview.contains("spring.md: would add"));
    assert_eq!(fs::read(&source).unwrap(), original.as_bytes());
    let card = repo.json(&["show", "1", "--board", "notes-tasklode"]);
    assert_eq!(
        card["body"],
        "# Mulch spring flowers\r\n\r\nKeep some dry leaves.  "
    );
    let copied = repo.0.join("notes-tasklode/spring.md");
    assert!(
        fs::read_to_string(copied)
            .unwrap()
            .contains("custom: [early, late] # preserve\r\n")
    );
    let extra = repo.0.join("notes-tasklode/keep.txt");
    fs::write(&extra, "After setup.").unwrap();

    repo.text(&["setup", "--undo"]);
    assert_eq!(fs::read(&config).unwrap(), before.as_bytes());
    assert_eq!(fs::read(&source).unwrap(), original.as_bytes());
    assert!(!repo.0.join("notes-tasklode/spring.md").exists());
    assert_eq!(fs::read_to_string(extra).unwrap(), "After setup.");
}

#[test]
fn setup_finds_deep_families_and_ranks_agent_folders_last() {
    let repo = Repo::empty();
    let deep = "docs/garden/plans/spring/weekly";
    fs::create_dir_all(repo.0.join(deep)).unwrap();
    let names = [
        "TODO.yml",
        "TODO-www.yml",
        "TODO-quark.yml",
        "tasks-other.yml",
        "tasks4.yml",
        "tasks5.yml",
    ];
    for name in names {
        fs::write(repo.0.join(deep).join(name), "- title: Plant mint\n").unwrap();
    }
    for dir in [".claude", ".codex", ".github/agents"] {
        fs::create_dir_all(repo.0.join(dir)).unwrap();
        fs::write(
            repo.0.join(dir).join("TODO.yml"),
            "- title: Plant mint\n".repeat(75),
        )
        .unwrap();
    }
    fs::write(repo.0.join(deep).join(".gitignore"), "/TODO-ignore.yml\n").unwrap();
    fs::write(
        repo.0.join(deep).join("TODO-ignore.yml"),
        "- title: Store seed\n",
    )
    .unwrap();
    let preview = repo.run(&["setup", "--no-serve"]);
    assert!(!preview.status.success());
    let preview = String::from_utf8(preview.stdout).unwrap();
    for file in &names[..3] {
        assert!(preview.contains(&format!("{deep}/{file}")), "{preview}");
    }
    assert!(preview.contains("Sibling task lists: "));
    for path in [".claude/", ".codex/", ".github/agents/", "TODO-ignore.yml"] {
        assert!(!preview.contains(path), "{preview}");
    }
}

#[test]
fn setup_configures_one_board_with_areas_or_separate_boards_with_source_names() {
    for layout in ["one", "separate"] {
        let repo = Repo::empty();
        for (path, title) in [
            ("TODO.yml", "Pack seeds"),
            ("TODO-www.yml", "Label seeds"),
            ("TODO-quark.yml", "Count seeds"),
        ] {
            fs::write(repo.0.join(path), format!("- title: {title}\n")).unwrap();
        }
        repo.text(&[
            "setup",
            "--yes",
            "--no-serve",
            "--no-mark-migrated",
            "--boards",
            layout,
            "--source",
            "TODO.yml",
            "--source",
            "TODO-www.yml",
            "--source",
            "TODO-quark.yml",
        ]);
        let config = Config::load(&repo.0).unwrap();
        let boards: Vec<_> = config
            .boards
            .iter()
            .map(|board| (board.id.as_str(), board.path.to_str().unwrap()))
            .collect();
        if layout == "one" {
            assert_eq!(boards, [("todo", "todo")]);
            let rows = repo.json(&["list"]);
            for (id, area) in [("TL-1", "todo"), ("TL-2", "www"), ("TL-3", "quark")] {
                assert!(
                    rows.as_array()
                        .unwrap()
                        .iter()
                        .any(|row| row["id"] == id && row["area"] == area),
                    "{rows}"
                );
            }
        } else {
            assert_eq!(
                boards,
                [
                    ("todo", "todo"),
                    ("todo-www", "todo-www"),
                    ("todo-quark", "todo-quark")
                ]
            );
            assert_eq!(repo.json(&["list", "--board", "todo-www"])[0]["id"], "TL-2");
        }
        repo.text(&["setup", "--undo"]);
        assert!(!repo.0.join("todo").exists());
    }
}

#[test]
fn setup_add_and_board_add_undo_leave_earlier_boards_in_place() {
    let repo = Repo::empty();
    repo.text(&["setup", "--yes", "--empty", "--no-serve"]);
    let config = repo.0.join(".tasklode/config.yml");
    let before = fs::read_to_string(&config)
        .unwrap()
        .replace("- id: todo", "- id: todo # Keep board ID comment")
        .replace(
            "path: \".tasklode/boards/todo\"",
            "path: \".tasklode/boards/todo\" # Keep board folder comment",
        );
    assert!(before.contains("# Keep board folder comment"));
    fs::write(&config, &before).unwrap();
    let before = before.into_bytes();
    assert!(repo.0.join(".tasklode/boards/todo").exists());
    assert_eq!(Config::load(&repo.0).unwrap().boards[0].id, "todo");
    fs::write(repo.0.join("TODO-www.yml"), "- title: Plant mint\n").unwrap();
    repo.text(&[
        "setup",
        "--add",
        "--yes",
        "--source",
        "TODO-www.yml",
        "--no-mark-migrated",
        "--no-serve",
    ]);
    let added = fs::read(&config).unwrap();
    assert!(String::from_utf8_lossy(&added).contains("# Keep board folder comment"));
    repo.text(&[
        "board",
        "add",
        "seeds",
        "--folder",
        "seeds",
        "--import",
        "TODO-www.yml",
        "--format",
        "yaml",
    ]);
    assert_eq!(
        Config::load(&repo.0)
            .unwrap()
            .boards
            .iter()
            .map(|board| board.id.as_str())
            .collect::<Vec<_>>(),
        ["todo", "todo-www", "seeds"]
    );
    assert_eq!(repo.json(&["list", "--board", "seeds"])[0]["id"], "TL-2");
    repo.text(&["setup", "--undo"]);
    assert_eq!(fs::read(&config).unwrap(), added);
    assert!(!repo.0.join("seeds").exists());
    repo.text(&["setup", "--undo"]);
    assert_eq!(fs::read(&config).unwrap(), before);
    assert!(!repo.0.join("todo-www").exists());
    assert!(repo.0.join(".tasklode/boards/todo").exists());
}

#[test]
fn setup_recognizes_existing_folders_and_keeps_original_task_bytes() {
    for (folder, explicit) in [
        ("garden/tasks", false),
        (".tasklode/boards/garden", false),
        (".tasklode/boards/ignored", true),
        (".", true),
    ] {
        let repo = Repo::empty();
        fs::create_dir_all(repo.0.join(folder)).unwrap();
        let path = repo.0.join(folder).join("plan.md");
        let before = "---\r\ntype: task\r\nid: SEED-42\r\ntitle: Label seeds\r\ntask_status: todo\r\ntask_area: Greenhouse\r\ncreated: 2026-01-01\r\ncustom: yes # keep\r\n---\r\nKeep these bytes.  ";
        fs::write(&path, before).unwrap();
        fs::write(repo.0.join("TODO.yml"), "- title: Plant mint\n").unwrap();
        let mut args = vec!["setup", "--yes", "--no-serve"];
        if explicit {
            args.extend(["--existing-folder", folder]);
        }
        assert!(repo.text(&args).contains("Use the existing folder"));
        assert_eq!(repo.json(&["list"])[0]["id"], "SEED-42");
        assert_eq!(
            Config::load(&repo.0)
                .unwrap()
                .defaults
                .areas
                .first()
                .unwrap(),
            "Greenhouse"
        );
        assert!(repo.text(&["validate"]).starts_with("ok:"));
        assert_eq!(fs::read(&path).unwrap(), before.as_bytes());
        repo.text(&["setup", "--undo"]);
        assert_eq!(fs::read(&path).unwrap(), before.as_bytes());
    }
}

#[test]
fn setup_imports_alongside_existing_tasks_in_ignored_nested_repositories() {
    let task = "---\ntype: task\nid: TL-42\ntitle: Sort seeds\ntask_status: todo\ncreated: 2026-01-01\ncustom: yes # keep\n---\nKeep this body.  ";
    let yaml = "- title: Label seed trays  \r\n";
    let second_yaml = "- title: Count seed packets\n- title: Water seedlings\n";
    let existing = "docs/proj/todo";
    let first = "docs/proj/TODO-www.yml";
    let second = "docs/proj/TODO-quark.yml";
    for (layout, git_file) in [("separate", false), ("one", true)] {
        let repo = Repo::empty();
        success(
            Command::new("git")
                .args(["init", "--quiet"])
                .current_dir(&repo.0)
                .output()
                .unwrap(),
        );
        fs::create_dir_all(repo.0.join(existing)).unwrap();
        let mut git = Command::new("git");
        git.args(["init", "--quiet"])
            .current_dir(repo.0.join("docs/proj"));
        let nested_git = if git_file {
            let path = repo.0.join(".git/nested");
            git.arg("--separate-git-dir").arg(&path);
            path
        } else {
            repo.0.join("docs/proj/.git")
        };
        success(git.output().unwrap());
        let root_ignore = if git_file {
            "/*\n!/.gitignore\nTODO-*.yml\n"
        } else {
            "/*\n!/.gitignore\n"
        };
        let originals = [
            (".gitignore", root_ignore),
            ("docs/.gitignore", "!*\n"),
            ("docs/proj/.gitignore", "/TODO-hidden.yml\n"),
            ("docs/TODO-parent.yml", yaml),
            ("docs/proj/TODO-hidden.yml", yaml),
            ("docs/proj/todo/seeds.md", task),
            (first, yaml),
            (second, second_yaml),
        ];
        for (path, content) in originals {
            fs::write(repo.0.join(path), content).unwrap();
        }
        fs::write(nested_git.join("TODO-metadata.yml"), yaml).unwrap();
        let preview = repo.run(&["setup", "--no-serve"]);
        assert_eq!(preview.status.code(), Some(1));
        let preview = String::from_utf8(preview.stdout)
            .unwrap()
            .replace('\\', "/");
        assert!(preview.contains("Suggested: 1, 2, 3"), "{preview}");
        assert!(
            preview.contains("docs/proj/todo (1 task file)"),
            "{preview}"
        );
        for path in ["Use the existing folder docs/proj/todo", first, second] {
            assert!(preview.contains(path), "{preview}");
        }
        for path in ["TODO-parent.yml", "TODO-hidden.yml", "TODO-metadata.yml"] {
            assert!(!preview.contains(path), "{preview}");
        }
        repo.text(&[
            "setup",
            "--yes",
            "--no-serve",
            "--existing-folder",
            r"docs/proj\\todo\\",
            "--source",
            first,
            "--source",
            second,
            "--boards",
            layout,
            "--mark-migrated",
        ]);
        let config = Config::load(&repo.0).unwrap();
        let board_ids: Vec<_> = config
            .boards
            .iter()
            .map(|board| board.id.as_str())
            .collect();
        let expected = if layout == "separate" {
            &["todo", "todo-www", "todo-quark"][..]
        } else {
            &["todo"][..]
        };
        assert_eq!(board_ids, expected);
        assert_eq!(
            config.boards[0].resolved_path,
            repo.0.canonicalize().unwrap().join(existing)
        );
        assert_eq!(
            fs::read(repo.0.join("docs/proj/todo/seeds.md")).unwrap(),
            task.as_bytes()
        );
        for (source, board, count) in [(first, "todo-www", 1), (second, "todo-quark", 2)] {
            let board = if layout == "separate" { board } else { "todo" };
            let marked = fs::read_to_string(repo.0.join(source)).unwrap();
            assert!(marked.starts_with("# MIGRATED TO TASKLODE: "));
            assert!(marked.contains(&format!("{count} TASKS | FOLDER: docs/proj/{board}")));
        }
        let tasks = repo.json(&["list"]);
        assert_eq!(
            tasks.as_array().unwrap().len(),
            if layout == "separate" { 1 } else { 4 }
        );
        repo.text(&["setup", "--undo"]);
        for (path, content) in originals {
            assert_eq!(
                fs::read(repo.0.join(path)).unwrap(),
                content.as_bytes(),
                "{path}"
            );
        }
        for path in [".tasklode", "docs/proj/todo-www", "docs/proj/todo-quark"] {
            assert!(!repo.0.join(path).exists(), "{path}");
        }
        assert_eq!(fs::read_dir(repo.0.join(existing)).unwrap().count(), 1);
        assert_eq!(
            fs::read(nested_git.join("TODO-metadata.yml")).unwrap(),
            yaml.as_bytes()
        );
    }
}

#[test]
fn setup_suggests_all_siblings_with_the_base_list_first() {
    let repo = Repo::empty();
    fs::create_dir(repo.0.join("docs")).unwrap();
    fs::write(repo.0.join("docs/TODO.yml"), "- title: Label seed tray\n").unwrap();
    fs::write(
        repo.0.join("docs/TODO-www.yml"),
        "- title: Check garden map\n- title: Update watering guide\n",
    )
    .unwrap();
    let output = repo.text(&["setup", "--yes", "--no-serve"]);
    let output = output.replace('\\', "/");
    assert!(output.contains("Suggested: 2, 1\n"), "{output}");
    assert!(output.contains("docs/TODO.yml — 1 entry (YAML)"));
    assert!(output.contains("docs/TODO-www.yml — 2 entries (YAML)"));
    assert!(output.contains("Mark as migrated (source files): docs/TODO.yml, docs/TODO-www.yml"));
    assert_eq!(repo.text(&["validate"]).trim(), "ok: 3 tasks in 1 boards");
    assert_eq!(Config::load(&repo.0).unwrap().boards[0].id, "todo");
}

#[test]
fn setup_discovery_skips_recorded_sources_and_migration_headers() {
    let repo = Repo::empty();
    success(
        Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(&repo.0)
            .output()
            .unwrap(),
    );
    fs::write(repo.0.join(".gitignore"), "/.tasklode/\n").unwrap();
    let source = "TODO bulbs.md";
    let original = format!(
        "- [ ] {}\n  Keep these notes.\n",
        "Label bulbs carefully ".repeat(12).trim_end()
    );
    fs::write(repo.0.join(source), &original).unwrap();
    let output = repo.text(&[
        "setup",
        "--yes",
        "--no-serve",
        "--source",
        source,
        "--no-mark-migrated",
    ]);
    assert!(output.contains(".tasklode/ is ignored by git; board settings will not be shared or backed up. Add !/.tasklode/ to .gitignore, followed by /.tasklode/setup-manifest*.json to keep undo data local."));
    assert!(output.contains("Undo setup: tasklode setup --undo"));
    assert!(output.contains("Shortened titles: 1"));
    assert!(output.contains("with 1 task file\n"));
    assert!(!output.contains("Areas:"));
    assert!(!output.contains("shortened title;"));
    assert_eq!(fs::read_to_string(repo.0.join(source)).unwrap(), original);
    let config = Config::load(&repo.0).unwrap();
    let folder = &config.boards[0].path;
    let card = fs::read_dir(repo.0.join(folder))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let before = fs::read_to_string(&card).unwrap();
    assert_eq!(
        tasklode_core::Setup::imported_from(&before).as_deref(),
        Some(source)
    );
    repo.text(&["edit", "1", "--title", "Sort bulbs"]);
    let after = fs::read_to_string(&card).unwrap();
    assert_eq!(
        tasklode_core::Setup::imported_from(&after).as_deref(),
        Some(source)
    );
    assert_eq!(
        tasklode_core::TaskFile::parse(&before).unwrap().body(),
        tasklode_core::TaskFile::parse(&after).unwrap().body()
    );

    fs::write(
        repo.0.join("TODO-seeds.yml"),
        "# MIGRATED TO TASKLODE: 2026-01-01 | 1 TASKS | FOLDER: seeds\n- title: Count seeds\n",
    )
    .unwrap();
    let preview = repo.run(&["setup", "--add", "--no-serve"]);
    assert_eq!(preview.status.code(), Some(1));
    let preview = String::from_utf8(preview.stdout)
        .unwrap()
        .replace('\\', "/");
    assert!(
        preview.contains(&format!(
            "Already imported (skipped): {source} -> todo-bulbs"
        )),
        "{preview}"
    );
    assert!(preview.contains("Already imported (skipped): TODO-seeds.yml -> seeds"));
    assert!(preview.contains("Suggested: e"));
    assert!(!preview.contains("entries (Markdown checklist)"));
}

#[test]
fn validate_warns_about_task_temporary_files() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let name = "TL-3-password-reset.tasklode-tmp";
    fs::write(repo.task(name), "partial write").unwrap();
    fs::write(repo.task("unrelated.tasklode-tmp.bak"), "keep").unwrap();
    fs::create_dir(repo.task("directory.tasklode-tmp")).unwrap();

    let result = repo.run(&["validate", "--json"]);
    assert!(result.status.success());
    let json: Value = serde_json::from_slice(&result.stdout).unwrap();
    let path = format!(".tasklode/boards/main/{name}");
    assert_eq!(json["ok"], true);
    assert_eq!(json["problems"].as_array().unwrap().len(), 1);
    assert_eq!(json["problems"][0]["warning"], true);
    assert_eq!(json["problems"][0]["path"], path);
    assert!(String::from_utf8_lossy(&result.stderr).contains(&format!("warning: {path}:")));
    assert_eq!(
        fs::read_to_string(repo.task(name)).unwrap(),
        "partial write"
    );
}

#[test]
fn validate_warns_about_lock_files_without_removing_them() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    fs::create_dir(repo.0.join(".tasklode/folder.lock")).unwrap();
    fs::create_dir(repo.0.join(".git")).unwrap();
    fs::write(repo.0.join(".git/tasklode-task-ids.lock"), "").unwrap();
    let locks = [".tasklode/renumber.lock", ".tasklode/task-ids.lock"];
    for path in locks {
        fs::write(repo.0.join(path), "keep").unwrap();
    }
    let result = repo.run(&["validate", "--json"]);
    assert!(result.status.success());
    let json: Value = serde_json::from_slice(&result.stdout).unwrap();
    let warnings = json["problems"].as_array().unwrap();
    assert_eq!(warnings.len(), locks.len());
    for (warning, path) in warnings.iter().zip(locks) {
        assert_eq!(warning["path"], path);
        assert_eq!(warning["warning"], true);
        assert!(
            warning["error"]
                .as_str()
                .unwrap()
                .contains("only if no Tasklode process is running")
        );
        assert!(String::from_utf8_lossy(&result.stderr).contains(&format!("warning: {path}:")));
        assert_eq!(fs::read_to_string(repo.0.join(path)).unwrap(), "keep");
    }
}

#[test]
fn validate_reports_an_unconfigured_area_as_a_warning() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    fs::write(repo.task("TL-1-seeds.md"), "---\ntype: task\nid: TL-1\ntitle: Sort seeds\ntask_status: todo\ntask_area: Greenhouse\ncreated: 2026-01-01\n---\n").unwrap();
    let result = repo.run(&["validate", "--json"]);
    assert!(result.status.success());
    let json: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(json["problems"][0]["warning"], true);
    assert!(String::from_utf8(result.stderr).unwrap().contains("warning: .tasklode/boards/main/TL-1-seeds.md: area \"Greenhouse\" is not listed in config.yml areas"));
}

#[test]
fn setup_migration_headers_round_trip_yaml_and_markdown() {
    use tasklode_core::ImportFormat;
    for (path, original, format) in [
        (
            "TODO.yml",
            "\u{feff}items:\r\n  - title: Store seeds  \r\n",
            ImportFormat::Yaml,
        ),
        ("TODO.md", "- [ ] Label seed tray  \n", ImportFormat::Gfm),
        ("todo.txt", "x Plant mint +garden\n", ImportFormat::TodoTxt),
    ] {
        let repo = Repo::empty();
        fs::write(repo.0.join(path), original).unwrap();
        repo.text(&["setup", "--yes", "--no-serve", "--source", path]);
        let marked = fs::read_to_string(repo.0.join(path)).unwrap();
        assert!(marked.contains("MIGRATED TO TASKLODE: "));
        assert!(marked.contains("1 TASKS | FOLDER: todo"));
        assert!(marked.contains("THIS FILE IS NO LONGER USED; add and change tasks with Tasklode"));
        assert!(marked.ends_with(original.trim_start_matches('\u{feff}')));
        assert_eq!(
            marked.starts_with('\u{feff}'),
            original.starts_with('\u{feff}')
        );
        assert_eq!(format.entries(&marked), 1);
        repo.text(&["setup", "--undo"]);
        assert_eq!(fs::read(repo.0.join(path)).unwrap(), original.as_bytes());
    }
}

#[test]
fn setup_undo_preserves_source_edits_and_csv_has_no_header() {
    let repo = Repo::empty();
    let yaml_path = repo.0.join("TODO.yml");
    let csv_path = repo.0.join("TODO-www.csv");
    let yaml = "- title: Plant mint\n";
    let csv = "title\nLabel seeds\n";
    fs::write(&yaml_path, yaml).unwrap();
    fs::write(&csv_path, csv).unwrap();
    repo.text(&[
        "setup",
        "--yes",
        "--no-serve",
        "--mark-migrated",
        "--source",
        "TODO.yml",
        "--source",
        "TODO-www.csv",
    ]);
    assert_eq!(fs::read_to_string(&csv_path).unwrap(), csv);
    let revised = "- title: Plant thyme\n";
    let marked = fs::read_to_string(&yaml_path)
        .unwrap()
        .replace(yaml, revised);
    fs::write(&yaml_path, marked).unwrap();
    repo.text(&["setup", "--undo"]);
    assert_eq!(fs::read_to_string(yaml_path).unwrap(), revised);
    assert_eq!(fs::read_to_string(csv_path).unwrap(), csv);
}

#[test]
fn claim_uses_the_configured_progress_column_and_refuses_a_second_claim() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    for member in ["@sam", "@jo"] {
        repo.text(&["user", "add", member, "--kind", "agent"]);
    }
    let file = repo.0.join(".tasklode/config.yml");
    let settings = fs::read_to_string(&file).unwrap();
    let settings = settings.replace(
        "statuses: [todo, in-progress, review, done]",
        "statuses:\n  - todo\n  - queued\n  - id: work\n    in_progress: true\n  - review\n  - done",
    );
    fs::write(
        file,
        format!("{settings}fields: {{assignees: owner, status: state}}\n"),
    )
    .unwrap();
    let original = "---\r\ntype: task\r\nid: TL-1\r\ntitle: Draft\r\nstate: queued # keep\r\nowner: [\"@sam\"]\r\ncreated: 2026-01-01\r\nunknown: {a: b}\r\n---\r\nBody without a final newline";
    let path = repo.task("item.md");
    fs::write(&path, original).unwrap();

    let claimed = repo.json(&["next", "--status", "queued", "--claim", "--as", "@jo"]);
    assert_eq!(claimed["status"], "work");
    assert_eq!(claimed["assignees"], json!(["@sam", "@jo"]));
    assert_eq!(claimed["updated_by"], "@jo");
    let after = without_status_since(&fs::read_to_string(&path).unwrap());
    let updated = after
        .split("\r\n")
        .find(|line| line.starts_with("updated: "))
        .unwrap();
    let expected = original
        .replace("state: queued", "state: work")
        .replace("owner: [\"@sam\"]", "owner: [\"@sam\", \"@jo\"]")
        .replace(
            "\r\n---\r\n",
            &format!("\r\n{updated}\r\nupdated_by: \"@jo\"\r\n---\r\n"),
        );
    assert_eq!(after, expected);

    let second = repo.run(&["claim", "1", "--as", "@sam"]);
    assert_eq!(second.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&second.stderr).contains("choose another task"));
    assert_eq!(
        without_status_since(&fs::read_to_string(path).unwrap()),
        after
    );
}

#[test]
fn next_claim_skips_assigned_work_in_the_same_column() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    repo.text(&["user", "add", "@sam", "--kind", "agent"]);
    repo.text(&[
        "new",
        "--title",
        "Taken",
        "--status",
        "in-progress",
        "--assignee",
        "@sam",
    ]);
    repo.text(&["new", "--title", "Free", "--status", "in-progress"]);
    assert_eq!(
        repo.json(&["next", "--status", "in-progress"])["id"],
        "TL-1"
    );
    let args = ["next", "--status", "in-progress", "--claim", "--as", "@sam"];
    let claimed = repo.json(&args);
    assert_eq!(claimed["id"], "TL-2");
    assert_eq!(claimed["assignees"], json!(["@sam"]));
    let out = repo.command(&args).arg("--json").output().unwrap();
    json_error(&out, 1, "no_work");
}

#[test]
fn simultaneous_creations_return_distinct_ids_for_the_saved_tasks() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let children = ["Draft", "Publish"].map(|title| {
        repo.command(&["new", "--title", title, "--json"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    });
    let created = children.map(|child| {
        serde_json::from_str::<Value>(&success(child.wait_with_output().unwrap())).unwrap()
    });
    assert_ne!(created[0]["id"], created[1]["id"]);
    for task in created {
        let id = task["id"].as_str().unwrap();
        assert_eq!(repo.json(&["show", id])["title"], task["title"]);
    }
}

#[test]
fn simultaneous_claims_have_exactly_one_winner() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    for member in ["@sam", "@jo"] {
        repo.text(&["user", "add", member, "--kind", "agent"]);
    }
    repo.text(&["new", "--title", "Draft"]);

    let blocked = repo.task("TL-1-draft.tasklode-tmp");
    fs::write(&blocked, "simulated concurrent write").unwrap();
    let busy = repo.run(&["next", "--claim", "--as", "@sam", "--json"]);
    json_error(&busy, 3, "conflict");
    assert_eq!(
        fs::read_to_string(&blocked).unwrap(),
        "simulated concurrent write"
    );
    fs::remove_file(blocked).unwrap();

    let claim = |member| {
        repo.command(&["claim", "1", "--as", member])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let one = claim("@sam");
    let two = claim("@jo");
    let mut codes = [
        one.wait_with_output().unwrap(),
        two.wait_with_output().unwrap(),
    ]
    .map(|out| out.status.code().unwrap());
    codes.sort();
    assert_eq!(codes, [0, 3]);
    let card = repo.json(&["show", "1"]);
    assert_eq!(card["status"], "in-progress");
    assert_eq!(card["assignees"], json!([card["updated_by"]]));
}

#[test]
fn handoff_adds_then_replaces_only_its_section_and_moves_in_one_write() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    repo.text(&["user", "add", "@jo", "--kind", "agent"]);
    let path = repo.task("item.md");
    let front = "---\r\ntype: task\r\nid: TL-1\r\ntitle: Example\r\ntask_status: in-progress # keep\r\ncreated: 2026-01-01\r\nunknown: {a: b}\r\n---\r\n";
    let body =
        "\r\n## Description\nKeep this.  \r\n```md\r\n## Handoff\r\n```\r\nNo trailing newline";
    fs::write(&path, format!("{front}{body}")).unwrap();

    let first = repo.json(&[
        "handoff",
        "1",
        "--as",
        "@jo",
        "--done",
        "Drafted",
        "--done",
        "Edited",
        "--checked",
        "Lint",
        "--not-checked",
        "Browser",
        "--ask",
        "Choose a title",
    ]);
    assert_eq!(first["status"], "review");
    assert_eq!(first["has_handoff"], true);
    assert_eq!(
        first["body"],
        format!(
            "{body}\r\n\r\n## Handoff\r\n\r\n- Done: Drafted\r\n- Done: Edited\r\n- Checked: Lint\r\n- Not checked: Browser\r\n- Needs your decision: Choose a title\r\n"
        )
    );

    let side = "\r\n\r\n## Notes\n- Keep this.  \nLast line";
    let first_text = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{first_text}{side}")).unwrap();
    let second = repo.json(&[
        "handoff", "1", "--as", "@jo", "--status", "review", "--done", "Revised",
    ]);
    assert_eq!(
        second["body"],
        format!("{body}\r\n\r\n## Handoff\r\n\r\n- Done: Revised\r\n{side}")
    );
    assert_eq!(second["status"], "review");
    let written = fs::read_to_string(&path).unwrap();
    assert!(
        without_status_since(&written).starts_with(
            &front
                .replace("task_status: in-progress", "task_status: review")
                .replace("\r\n---\r\n", "\r\nupdated: \"")
        )
    );
    assert_eq!(second["updated_by"], "@jo");

    let out = repo.run(&["handoff", "1", "--as", "@jo", "--done", "Multi\nline"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(fs::read_to_string(path).unwrap(), written);
}

fn link_task(id: u32, status: &str, extra: &str) -> String {
    format!(
        "\u{feff}---\r\ntype: task\r\nid: TL-{id}\r\ntitle: Garden task {id}\r\ntask_status: {status}\r\n{extra}custom: {{ color: 'blue' }} # keep\r\ncreated: 2000-01-01\r\n---\r\n\r\n# Planting notes\r\nKeep this byte for byte."
    )
}

fn without_update(text: &str) -> String {
    text.split_inclusive('\n')
        .filter(|line| !line.starts_with("updated: ") && !line.starts_with("status_since: "))
        .collect()
}

/// Drop the column-entry time that every status change writes.
fn without_status_since(text: &str) -> String {
    text.split_inclusive('\n')
        .filter(|line| !line.starts_with("status_since: "))
        .collect()
}

#[test]
fn links_round_trip_and_compute_both_reverse_directions() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let old = link_task(
        5,
        "todo",
        "blocked_by: [TL-4] # keep\r\nnext_steps:\r\n  - TL-8\r\n",
    );
    fs::write(repo.task("middle.md"), &old).unwrap();
    for id in [4, 7, 8, 9] {
        fs::write(repo.task(&format!("{id}.md")), link_task(id, "done", "")).unwrap();
    }
    let initial = repo.json(&["show", "TL-5"]);
    assert_eq!(initial["blocked_by"], json!(["TL-4"]));
    assert_eq!(initial["next_steps"], json!(["TL-8"]));

    let linked = repo.json(&["link", "5", "--blocked-by", "TL-4", "TL-7"]);
    assert_eq!(linked["blocked_by"], json!(["TL-4", "TL-7"]));
    assert_eq!(linked["ready"], true);
    repo.text(&["link", "TL-5", "--next", "TL-9"]);
    let added = old
        .replace("[TL-4]", "[TL-4, TL-7]")
        .replace("  - TL-8\r\n", "  - TL-8\r\n  - TL-9\r\n");
    assert_eq!(
        without_update(&fs::read_to_string(repo.task("middle.md")).unwrap()),
        added
    );

    let blocker = repo.json(&["show", "TL-4", "--fields", "blocked_by,blocks,ready"]);
    assert_eq!(
        blocker,
        json!({"blocked_by": [], "blocks": ["TL-5"], "ready": true})
    );
    assert_eq!(
        repo.json(&["show", "TL-9"])["previous_steps"],
        json!(["TL-5"])
    );
    assert!(
        repo.text(&["show", "TL-5"])
            .contains("Next steps: TL-8, TL-9")
    );

    repo.text(&["unlink", "TL-5", "--blocked-by", "TL-7"]);
    repo.text(&["unlink", "TL-5", "--next", "TL-9"]);
    assert_eq!(
        without_update(&fs::read_to_string(repo.task("middle.md")).unwrap()),
        old
    );
    assert_eq!(repo.json(&["show", "TL-9"])["previous_steps"], json!([]));
}

#[test]
fn link_insertion_rolls_back_both_files_on_write_failure() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let source = link_task(13, "todo", "");
    let dependent = link_task(5, "todo", "blocked_by: [TL-7, TL-4] # ordered\r\n");
    fs::write(repo.task("middle.md"), &source).unwrap();
    fs::write(repo.task("dependent.md"), &dependent).unwrap();
    fs::write(repo.task("first.md"), link_task(4, "done", "")).unwrap();
    fs::write(repo.task("parallel.md"), link_task(7, "done", "")).unwrap();
    let args = ["link", "TL-13", "--after", "TL-4", "--before", "TL-5"];
    let busy = repo.task("dependent.tasklode-tmp");
    fs::write(&busy, "").unwrap();
    assert!(!repo.run(&args).status.success());
    assert_eq!(fs::read_to_string(repo.task("middle.md")).unwrap(), source);
    assert_eq!(
        fs::read_to_string(repo.task("dependent.md")).unwrap(),
        dependent
    );
    fs::remove_file(busy).unwrap();

    let result = repo.json(&args);
    assert_eq!(result["blocked_by"], json!(["TL-4"]));
    assert_eq!(result["blocks"], json!(["TL-5"]));
    let expected = source.replace(
        "created: 2000-01-01\r\n",
        "created: 2000-01-01\r\nblocked_by: [TL-4]\r\n",
    );
    assert_eq!(
        without_update(&fs::read_to_string(repo.task("middle.md")).unwrap()),
        expected
    );
    assert_eq!(
        without_update(&fs::read_to_string(repo.task("dependent.md")).unwrap()),
        dependent.replace("[TL-7, TL-4]", "[TL-7, TL-13]")
    );
    assert!(!repo.run(&args).status.success());
}

#[test]
fn next_checks_all_blockers_including_archived_and_other_boards() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let config = repo.0.join(".tasklode/config.yml");
    let settings = format!(
        "{}  - id: supplies\n    path: supplies\n",
        fs::read_to_string(&config).unwrap()
    );
    fs::write(&config, &settings).unwrap();
    fs::create_dir(repo.0.join("supplies")).unwrap();
    let first = link_task(1, "todo", "blocked_by: [TL-3, TL-4]\r\n");
    fs::write(repo.task("first.md"), &first).unwrap();
    fs::write(
        repo.task("fallback.md"),
        link_task(2, "todo", "next_steps: [TL-1]\r\n"),
    )
    .unwrap();
    fs::write(
        repo.task("archived.md"),
        link_task(3, "done", "archived: true\r\n"),
    )
    .unwrap();
    let other = repo.0.join("supplies/order.md");
    fs::write(&other, link_task(4, "in-progress", "")).unwrap();

    repo.text(&["user", "add", "@gardener", "--kind", "agent"]);
    let claim = repo.run(&["claim", "TL-1", "--as", "@gardener"]);
    assert_eq!(claim.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&claim.stderr).contains("waiting for unfinished prerequisites")
    );
    assert_eq!(repo.json(&["next"])["id"], "TL-2");
    assert_eq!(repo.json(&["show", "TL-1"])["ready"], false);
    fs::write(&config, format!("{settings}respect_blocked_by: false\n")).unwrap();
    assert_eq!(repo.json(&["next"])["id"], "TL-1");
    assert_eq!(repo.json(&["next"])["ready"], false);
    fs::write(&config, settings).unwrap();
    fs::write(&other, link_task(4, "done", "")).unwrap();
    assert_eq!(repo.json(&["next"])["id"], "TL-1");
    assert_eq!(repo.json(&["next"])["ready"], true);
}

#[test]
fn link_validation_reports_unknown_ids_cycles_and_warnings() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    fs::write(
        repo.task("early.md"),
        link_task(1, "done", "blocked_by: [TL-2]\r\n"),
    )
    .unwrap();
    fs::write(
        repo.task("drawing.md"),
        link_task(2, "in-progress", "blocked_by: [TL-3]\r\n"),
    )
    .unwrap();
    fs::write(
        repo.task("review.md"),
        link_task(3, "todo", "next_steps: [TL-999]\r\n"),
    )
    .unwrap();
    assert!(
        !repo
            .run(&["link", "TL-1", "--next", "TL-3"])
            .status
            .success()
    );
    assert!(
        !repo
            .run(&["link", "TL-1", "--blocked-by", "TL-999"])
            .status
            .success()
    );

    let unknown = repo.run(&["validate", "--json"]);
    assert_eq!(unknown.status.code(), Some(1));
    let result: Value = serde_json::from_slice(&unknown.stdout).unwrap();
    let problems = result["problems"].as_array().unwrap();
    assert!(problems.iter().any(|problem| {
        problem["error"]
            .as_str()
            .unwrap()
            .contains("unknown task ID `TL-999`")
    }));
    assert_eq!(
        problems
            .iter()
            .filter(|problem| problem["warning"] == true)
            .count(),
        2
    );

    fs::write(repo.task("review.md"), link_task(3, "todo", "")).unwrap();
    let warnings = repo.run(&["validate", "--json"]);
    assert!(warnings.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&warnings.stdout).unwrap()["ok"],
        true
    );
    assert!(String::from_utf8_lossy(&warnings.stderr).starts_with("warning: "));

    fs::write(
        repo.task("review.md"),
        link_task(3, "todo", "blocked_by: [TL-1]\r\n"),
    )
    .unwrap();
    let cycle = repo.run(&["validate"]);
    assert_eq!(cycle.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&cycle.stderr).contains("task link cycle"));
}

#[test]
fn previews_duplicate_repairs_and_runs_them_before_a_cli_write() {
    let repo = Repo::demo();
    let original = fs::read_to_string(repo.task(TL2)).unwrap();
    let duplicate = repo.task("TL-2-zzz.md");
    fs::write(&duplicate, &original).unwrap();
    let preview = repo.json(&["renumber", "--dry-run"]);
    assert_eq!(preview.as_array().unwrap().len(), 1);
    assert_eq!(preview[0]["old_id"], "TL-2");
    let new_path = repo.0.join(preview[0]["new_path"].as_str().unwrap());
    assert!(!new_path.exists());
    assert!(!repo.run(&["validate"]).status.success());
    assert_eq!(fs::read_to_string(&duplicate).unwrap(), original);
    repo.text(&["--as", "@anna", "new", "--title", "Test duplicate repair"]);
    assert!(!duplicate.exists());
    assert!(
        fs::read_to_string(new_path)
            .unwrap()
            .contains(r#"updated_by: "@anna""#)
    );
    assert_eq!(repo.json(&["renumber"]), json!([]));
}

fn board_repo() -> Repo {
    let repo = Repo::empty();
    for dir in [MAIN, ".tasklode/boards/seeds", "docs/nursery"] {
        fs::create_dir_all(repo.0.join(dir)).unwrap();
    }
    fs::write(
        repo.0.join(".tasklode/config.yml"),
        "# Project settings\nstatuses: [todo, done]\ndefault_board: main # preferred\n\
         boards: # board folders\n  - id: main # first board\n    path: .tasklode/boards/main # main folder\n\
         \x20   custom: keep\n  # Seed stock\n  - id: seeds # second board\n    path: .tasklode/boards/seeds\n\
         \x20 - id: nursery\n    path: docs/nursery\n",
    )
    .unwrap();
    repo
}

const BOARD_TASK: &str = "---\ntype: task\nid: TL-1\ntitle: Sort seeds\ntask_status: todo\ncreated: 2026-01-01\ncustom: 'keep' # exact\n---\n\nSort by planting season.\n";

#[test]
fn task_id_commands_find_tasks_outside_the_default_board() {
    let repo = board_repo();
    let seeds = repo.0.join(".tasklode/boards/seeds/TL-1-seeds.md");
    fs::write(&seeds, BOARD_TASK).unwrap();

    assert_eq!(repo.json(&["show", "#1"])["title"], "Sort seeds");
    repo.text(&["edit", "tl-1", "--title", "Sort flower seeds"]);
    repo.text(&["move", "1", "--status", "done"]);
    let moved = repo.json(&["show", "TL-1"]);
    assert_eq!(moved["title"], "Sort flower seeds");
    assert_eq!(moved["status"], "done");
    let expected = BOARD_TASK
        .replace("Sort seeds", "Sort flower seeds")
        .replace("task_status: todo", "task_status: done");
    let written = fs::read_to_string(&seeds).unwrap();
    // A move adds a rank and both writes update the timestamp.
    let rank = written
        .lines()
        .find(|line| line.starts_with("rank: "))
        .unwrap();
    assert_eq!(
        without_update(&written).replace(&format!("{rank}\n"), ""),
        expected
    );

    let wrong = repo.run(&["show", "TL-1", "--board", "main"]);
    assert_eq!(wrong.status.code(), Some(1));
    let error = String::from_utf8_lossy(&wrong.stderr);
    assert!(
        error.contains("`main`") && error.contains("`seeds`"),
        "{error}"
    );

    repo.text(&["archive", "TL-1"]);
    repo.text(&["restore", "TL-1"]);
    assert_eq!(repo.json(&["show", "TL-1"])["status"], "done");
}

#[test]
fn working_board_defaults_and_refuses_a_predicted_id_on_another_board() {
    let repo = board_repo();
    let guarded = |args: &[&str]| {
        repo.command(args)
            .env("TASKLODE_BOARD", "seeds")
            .output()
            .unwrap()
    };

    let predicted = "TL-1";
    let other = repo.json(&["new", "--title", "Water plants", "--board", "main"]);
    assert_eq!(other["id"], predicted);
    let path = repo.0.join(other["path"].as_str().unwrap());
    let before = fs::read(&path).unwrap();

    let created: Value = serde_json::from_str(&success(guarded(&[
        "new",
        "--title",
        "Sort seeds",
        "--status",
        "done",
        "--json",
    ])))
    .unwrap();
    let id = created["id"].as_str().unwrap();
    assert_ne!(id, predicted);
    assert_eq!(created["board"], "seeds");
    assert_eq!(created["title"], "Sort seeds");

    let listed: Value = serde_json::from_str(&success(guarded(&["list", "--json"]))).unwrap();
    assert_eq!(ids(&listed), [id]);
    assert_eq!(listed[0]["status"], "done");

    for args in [
        &["move", predicted, "--status", "done"][..],
        &["show", predicted],
    ] {
        let out = guarded(args);
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            error.contains("`seeds`") && error.contains("--board main"),
            "{error}"
        );
    }
    assert_eq!(fs::read(path).unwrap(), before);
    assert_eq!(
        success(guarded(&[
            "move", predicted, "--status", "done", "--board", "main"
        ])),
        "TL-1 [main] \"Water plants\": status todo -> done\n"
    );
    let shown: Value = serde_json::from_str(&success(guarded(&[
        "show",
        predicted,
        "--board",
        "main",
        "--fields",
        "board,title,status",
        "--json",
    ])))
    .unwrap();
    assert_eq!(
        shown,
        json!({"board": "main", "title": "Water plants", "status": "done"})
    );
}

#[test]
fn new_confirmation_shortens_long_unicode_titles() {
    let repo = board_repo();
    let title = "Ć".repeat(80);
    let created = repo.text(&["new", "--board", "seeds", "--title", &title]);
    assert!(created.starts_with(&format!("TL-1 [seeds] \"{}…\": created ", "Ć".repeat(59))));
    assert_eq!(repo.json(&["show", "TL-1"])["title"], title);
}

#[test]
fn working_board_guards_both_tasks_edited_by_link_insertion() {
    let repo = board_repo();
    let middle = repo.0.join(".tasklode/boards/seeds/middle.md");
    let successor = repo.task("successor.md");
    let middle_text = link_task(2, "todo", "");
    let successor_text = link_task(3, "todo", "blocked_by: [TL-1]\r\n");
    fs::write(repo.task("first.md"), link_task(1, "done", "")).unwrap();
    fs::write(&middle, &middle_text).unwrap();
    fs::write(&successor, &successor_text).unwrap();
    let args = ["link", "TL-2", "--after", "TL-1", "--before", "TL-3"];
    let refused = repo
        .command(&args)
        .env("TASKLODE_BOARD", "seeds")
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(1));
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(
        error.contains("`TL-3`") && error.contains("`main`"),
        "{error}"
    );
    assert_eq!(fs::read_to_string(middle).unwrap(), middle_text);
    assert_eq!(fs::read_to_string(successor).unwrap(), successor_text);

    let result = repo.json(&args);
    assert_eq!(result["board"], "seeds");
    assert_eq!(result["blocked_by"], json!(["TL-1"]));
    assert_eq!(repo.json(&["show", "TL-3"])["blocked_by"], json!(["TL-2"]));
}

#[test]
fn duplicate_task_id_errors_name_boards_and_leave_files_untouched() {
    let repo = board_repo();
    let main = repo.task("TL-1-main.md");
    let seeds = repo.0.join(".tasklode/boards/seeds/TL-1-seeds.md");
    fs::write(&main, BOARD_TASK).unwrap();
    fs::write(&seeds, BOARD_TASK).unwrap();
    let edit = [
        "edit",
        "TL-1",
        "--title",
        "Must stay unchanged",
        "--board",
        "seeds",
    ];
    for args in [&["show", "TL-1"][..], &edit] {
        let out = repo.run(args);
        assert!(!out.status.success());
        let error = String::from_utf8_lossy(&out.stderr);
        for expected in [
            "duplicate task ID `TL-1`",
            "`main`",
            "`seeds`",
            "tasklode renumber",
        ] {
            assert!(error.contains(expected), "{error}");
        }
    }
    assert_eq!(fs::read_to_string(main).unwrap(), BOARD_TASK);
    assert_eq!(fs::read_to_string(seeds).unwrap(), BOARD_TASK);
}

#[test]
fn links_find_owners_and_validate_targets_across_boards() {
    let repo = board_repo();
    let seeds = repo.0.join(".tasklode/boards/seeds/TL-1-seeds.md");
    fs::write(&seeds, BOARD_TASK).unwrap();
    fs::write(repo.task("TL-2-plant.md"), link_task(2, "todo", "")).unwrap();

    let linked = repo.json(&["link", "TL-1", "--blocked-by", "TL-2"]);
    assert_eq!(linked["blocked_by"], json!(["TL-2"]));
    assert_eq!(linked["board"], "seeds");
    assert_eq!(linked["title"], "Sort seeds");
    let cycle = repo.run(&["link", "TL-2", "--blocked-by", "TL-1"]);
    assert!(!cycle.status.success());
    assert!(String::from_utf8_lossy(&cycle.stderr).contains("would create a cycle"));

    fs::write(
        repo.0.join("docs/nursery/TL-2-plant.md"),
        link_task(2, "todo", ""),
    )
    .unwrap();
    let duplicate = repo.run(&["link", "TL-1", "--blocked-by", "TL-2", "--board", "seeds"]);
    assert!(!duplicate.status.success());
    let error = String::from_utf8_lossy(&duplicate.stderr);
    for expected in ["`TL-2`", "`main`", "`nursery`", "tasklode renumber"] {
        assert!(error.contains(expected), "{error}");
    }
    fs::remove_file(repo.0.join("docs/nursery/TL-2-plant.md")).unwrap();
    assert_eq!(
        repo.text(&["unlink", "TL-1", "--blocked-by", "TL-2"]),
        "TL-1 [seeds] \"Sort seeds\": links removed\n"
    );
    assert_eq!(
        without_update(&fs::read_to_string(seeds).unwrap()),
        BOARD_TASK.replace("\n---\n\n", "\nblocked_by: []\n---\n\n")
    );
}

#[test]
fn board_rename_preserves_config_and_optionally_renames_folder() {
    let repo = board_repo();
    let config = repo.0.join(".tasklode/config.yml");
    let before = fs::read_to_string(&config).unwrap();
    let name = "TL-1-sort-seeds.md";
    fs::write(repo.task(name), BOARD_TASK).unwrap();

    assert!(repo.json(&["board", "rename", "main", "garden", "--dry-run"])["dry_run"] == true);
    assert_eq!(fs::read_to_string(&config).unwrap(), before);
    repo.text(&["board", "rename", "main", "garden"]);
    let renamed = before
        .replace("id: main", "id: garden")
        .replace("default_board: main", "default_board: garden");
    assert_eq!(fs::read_to_string(&config).unwrap(), renamed);
    assert_eq!(fs::read_to_string(repo.task(name)).unwrap(), BOARD_TASK);
    assert!(
        !repo
            .run(&["board", "rename", "garden", "flowers", "--move-folder"])
            .status
            .success()
    );

    let source = repo.0.join(".tasklode/boards/seeds").join(name);
    fs::write(&source, BOARD_TASK).unwrap();
    let target = repo.0.join(".tasklode/boards/flowers");
    fs::create_dir(&target).unwrap();
    assert!(
        !repo
            .run(&["board", "rename", "seeds", "flowers", "--move-folder"])
            .status
            .success()
    );
    fs::remove_dir(&target).unwrap();
    fs::write(
        &config,
        renamed.replace(
            "path: .tasklode/boards/seeds",
            r"path: .tasklode/boards\seeds\\",
        ),
    )
    .unwrap();
    repo.text(&["board", "rename", "seeds", "flowers", "--move-folder"]);
    assert!(!source.exists());
    assert_eq!(fs::read_to_string(target.join(name)).unwrap(), BOARD_TASK);
    assert_eq!(
        fs::read_to_string(config).unwrap(),
        renamed.replace(
            "id: seeds # second board\n    path: .tasklode/boards/seeds",
            "id: flowers # second board\n    path: \".tasklode/boards/flowers\"",
        )
    );
}

#[test]
fn board_move_normalizes_path_and_preserves_task_bytes() {
    let repo = board_repo();
    let name = "TL-1-sort-seeds.md";
    let config = repo.0.join(".tasklode/config.yml");
    let before = fs::read_to_string(&config).unwrap();
    fs::write(repo.task(name), BOARD_TASK).unwrap();
    assert!(
        !repo
            .run(&["board", "move", "main", "docs/nursery"])
            .status
            .success()
    );
    assert_eq!(
        repo.json(&["board", "move", "main", r"docs\garden", "--dry-run"])["folder"],
        "docs/garden"
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), before);
    assert!(!repo.0.join("docs/garden").exists());
    repo.text(&["board", "move", "main", r"docs\garden"]);
    assert!(!repo.0.join(MAIN).exists());
    assert_eq!(
        fs::read_to_string(repo.0.join("docs/garden").join(name)).unwrap(),
        BOARD_TASK
    );
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        before.replace("path: .tasklode/boards/main", "path: \"docs/garden\"")
    );

    let settings = Config::board_settings(&repo.0).unwrap();
    Config::change_board(
        &repo.0,
        &settings.version,
        tasklode_core::BoardChange::SetPath {
            id: "nursery",
            path: Path::new(r"docs\new-nursery"),
        },
    )
    .unwrap();
    assert!(repo.0.join("docs/new-nursery").is_dir());
    assert!(
        fs::read_to_string(config)
            .unwrap()
            .contains("path: \"docs/new-nursery\"")
    );
}

#[test]
fn board_remove_keeps_files_unless_requested_and_refuses_last_board() {
    let repo = board_repo();
    let name = "TL-1-sort-seeds.md";
    let config = repo.0.join(".tasklode/config.yml");
    let before = fs::read_to_string(&config).unwrap();
    let nursery = repo.0.join("docs/nursery");
    fs::write(repo.task(name), BOARD_TASK).unwrap();
    fs::write(nursery.join(name), BOARD_TASK).unwrap();
    repo.text(&["board", "remove", "main"]);
    let after_remove = before.replace("default_board: main", "default_board: seeds").replace(
        "  - id: main # first board\n    path: .tasklode/boards/main # main folder\n    custom: keep\n", ""
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), after_remove);
    assert_eq!(fs::read_to_string(repo.task(name)).unwrap(), BOARD_TASK);
    repo.text(&["board", "remove", "nursery", "--delete-files", "--dry-run"]);
    assert!(nursery.join(name).is_file());
    assert_eq!(fs::read_to_string(&config).unwrap(), after_remove);
    repo.text(&["board", "remove", "nursery", "--delete-files"]);
    assert!(!nursery.exists());
    let last = fs::read_to_string(&config).unwrap();
    assert_eq!(
        last,
        after_remove.replace("  - id: nursery\n    path: docs/nursery\n", "")
    );
    let refused = repo.run(&["board", "remove", "seeds", "--delete-files"]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("last board"));
    assert_eq!(fs::read_to_string(config).unwrap(), last);
    assert!(repo.0.join(".tasklode/boards/seeds").is_dir());
}

#[test]
fn board_default_reorders_and_list_counts_only_open_tasks() {
    let repo = board_repo();
    let config = repo.0.join(".tasklode/config.yml");
    let before = fs::read_to_string(&config).unwrap();
    repo.text(&["board", "default", "seeds", "--dry-run"]);
    assert_eq!(fs::read_to_string(&config).unwrap(), before);
    repo.text(&["board", "default", "seeds"]);
    let entry = "  - id: seeds # second board\n    path: .tasklode/boards/seeds\n";
    assert_eq!(
        fs::read_to_string(config).unwrap(),
        before
            .replace("default_board: main", "default_board: seeds")
            .replace(entry, "")
            .replace("  - id: main", &format!("{entry}  - id: main"))
    );
    assert_eq!(
        Config::load(&repo.0).unwrap().default_board_id(),
        Some("seeds")
    );

    fs::write(repo.task("TL-1-sort-seeds.md"), BOARD_TASK).unwrap();
    fs::write(
        repo.task("TL-2-plant.md"),
        BOARD_TASK.replace("TL-1", "TL-2").replace("todo", "done"),
    )
    .unwrap();
    fs::write(
        repo.task("TL-3-water.md"),
        BOARD_TASK
            .replace("TL-1", "TL-3")
            .replace("custom:", "archived: true\ncustom:"),
    )
    .unwrap();
    fs::write(repo.task("notes.md"), "# Notes").unwrap();

    let rows = repo.json(&["board", "list"]);
    assert_eq!(ids(&rows), ["seeds", "main", "nursery"]);
    assert_eq!(rows[0]["open_task_count"], 0);
    assert_eq!(
        rows[1],
        json!({"id": "main", "folder": MAIN, "open_task_count": 1})
    );
}

fn status_command(settings: &Repo, args: &[&str]) -> Command {
    let mut command = settings.command(args);
    command
        .env("HOME", &settings.0)
        .env("XDG_CONFIG_HOME", &settings.0)
        .env("XDG_STATE_HOME", &settings.0)
        .env("APPDATA", &settings.0)
        .env("LOCALAPPDATA", &settings.0);
    command
}

#[test]
fn status_shows_board_counts_and_registered_addresses() {
    let settings = Repo::empty();
    let repo = board_repo();
    repo.text(&["board", "remove", "nursery"]);
    fs::write(repo.task("TL-1-sort-seeds.md"), BOARD_TASK).unwrap();
    fs::write(
        repo.0.join(".tasklode/boards/seeds/TL-2-plant.md"),
        BOARD_TASK.replace("TL-1", "TL-2").replace("todo", "done"),
    )
    .unwrap();

    success(
        status_command(&settings, &["service", "add"])
            .current_dir(&repo.0)
            .output()
            .unwrap(),
    );
    let missing_root = {
        let missing = Repo::demo();
        success(
            status_command(&settings, &["service", "add"])
                .current_dir(&missing.0)
                .output()
                .unwrap(),
        );
        missing.0.canonicalize().unwrap()
    };

    let stdout = success(
        status_command(&settings, &["status"])
            .current_dir(repo.0.join(MAIN))
            .output()
            .unwrap(),
    );
    assert!(stdout.contains(concat!("Tasklode ", env!("CARGO_PKG_VERSION"))));
    assert!(stdout.contains("Repository folder is missing or inaccessible"));
    assert!(stdout.contains("tasklode service remove PATH"));
    assert!(stdout.contains("main\t.tasklode/boards/main\t1"));
    assert!(stdout.contains("seeds\t.tasklode/boards/seeds\t0"));

    let status: Value = serde_json::from_str(&success(
        status_command(&settings, &["--status", "--json", "--root"])
            .arg(repo.0.join(MAIN))
            .output()
            .unwrap(),
    ))
    .unwrap();
    let service = &status["service"];
    let repositories = service["repositories"].as_array().unwrap();
    let slug = repositories[0]["slug"].as_str().unwrap();
    let board_url = format!("http://{slug}.tasklode.localhost:4280/");
    assert!(stdout.contains(&board_url));
    assert_eq!(
        status,
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "service": {
                "installed": service["installed"].as_bool().unwrap(),
                "running": service["running"].as_bool().unwrap(),
                "port": 4280,
                "url": "http://tasklode.localhost:4280/",
                "repositories": repositories,
            },
            "repository": {
                "root": repo.0.canonicalize().unwrap(),
                "url": board_url,
                "boards": repo.json(&["board", "list"]),
            },
        }),
    );
    assert_eq!(repositories.len(), 2);
    assert_eq!(
        repositories[0],
        json!({
            "slug": slug,
            "path": repo.0.canonicalize().unwrap(),
            "url": board_url,
            "warning": null,
        })
    );
    assert_eq!(repositories[1]["path"], json!(missing_root));
    assert_eq!(
        repositories[1]["warning"],
        "Repository folder is missing or inaccessible"
    );
}

#[test]
fn status_succeeds_outside_a_repository() {
    let settings = Repo::empty();
    let stdout = success(status_command(&settings, &["status"]).output().unwrap());
    assert!(stdout.contains("Outside a Tasklode repository"));
    assert!(stdout.contains("Run `tasklode` to set up or `cd` into a repository"));
    let status: Value = serde_json::from_str(&success(
        status_command(&settings, &["status", "--json"])
            .output()
            .unwrap(),
    ))
    .unwrap();
    assert_eq!(status["repository"], Value::Null);
    assert_eq!(status["service"]["repositories"], json!([]));
}

#[test]
fn version_forms_print_the_same_version_without_a_repository() {
    let repo = Repo::empty();
    assert_eq!(
        repo.json(&["version"]),
        json!({"version": env!("CARGO_PKG_VERSION")})
    );
    let expected = concat!("tasklode ", env!("CARGO_PKG_VERSION"), "\n");
    for form in ["version", "--version", "-V", "-v"] {
        assert_eq!(repo.text(&[form]), expected, "{form}");
    }
}

#[test]
fn grouped_help_and_agent_guide_are_available_without_a_repository() {
    let repo = Repo::empty();
    let help = repo.text(&["--help"]);
    assert!(help.starts_with("Task boards stored as Markdown files in git\n"));
    assert_eq!(repo.text(&["help"]), help);
    assert_eq!(repo.text(&["-h"]), help);
    for heading in [
        "Get started",
        "Work with tasks",
        "For agents",
        "Boards and people",
        "Maintenance",
    ] {
        assert!(help.contains(heading), "{help}");
    }
    assert!(help.contains("tasklode status"));
    assert!(help.contains("More: tasklode help <command> · tasklode help agents"));
    assert!(help.find("Maintenance").unwrap() < help.find("Options:").unwrap());
    assert!(!help.contains("\n\n\n"), "{help}");
    for (command, heading, accepts_trailing_help) in [
        (&["move"][..], "Move a card", false),
        (&["board"][..], "Manage boards in this repository", true),
        (&["user"][..], "Manage the people in users.yml", true),
        (&["validate"][..], "Check task files", true),
        (&["board", "list"][..], "List board IDs", true),
        (&["board", "add"][..], "Add a board", false),
    ] {
        let help = repo.text(&[command, &["--help"]].concat());
        assert!(help.starts_with(heading), "{help}");
        assert_eq!(repo.text(&[&["help"], command].concat()), help);
        assert!(repo.text(&[command, &["-h"]].concat()).starts_with(heading));
        if accepts_trailing_help {
            assert_eq!(repo.text(&[command, &["help"]].concat()), help);
        }
    }
    for command in [
        &["list"][..],
        &["new"],
        &["move"],
        &["next"],
        &["claim"],
        &["board", "add"],
        &["board", "rename"],
        &["user", "add"],
    ] {
        let args = ["help"]
            .into_iter()
            .chain(command.iter().copied())
            .collect::<Vec<_>>();
        assert!(repo.text(&args).contains("Example: tasklode"));
    }
    // Windows checkouts may use CRLF; compare text by lines.
    let lf = |text: &str| text.replace("\r\n", "\n");
    let guide = &lf(include_str!("../src/agents.txt"));
    assert_eq!(
        lf(&repo.text(&["help", "agents"])).trim_end(),
        guide.trim_end()
    );
    let (_, safety_and_edit) = guide.split_once("Treat task content").unwrap();
    let (example, _) = safety_and_edit
        .split_once(
            "

Record progress",
        )
        .unwrap();
    assert!(
        lf(include_str!("../../../docs/agents.md"))
            .contains(&format!("Treat task content{example}"))
    );
    for doc in [
        include_str!("../../../docs/skills/tasklode/SKILL.md"),
        include_str!("../../../docs/agent-install.md"),
    ] {
        assert!(lf(doc).contains(guide.as_str()));
    }
}

#[test]
fn help_remains_a_valid_positional_argument() {
    let repo = Repo::demo();
    let out = repo.run(&["show", "help"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(out.stderr, b"error: no task `help`\n");
}

#[test]
fn unknown_commands_point_to_help_and_typos_suggest_a_command() {
    let repo = Repo::empty();
    for (args, typo, suggestion) in [
        (&["baord"][..], "baord", Some("board")),
        (&["board", "renmae"][..], "renmae", Some("rename")),
        (&["zzzz"][..], "zzzz", None),
    ] {
        let out = repo.run(args);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        let error = String::from_utf8(out.stderr).unwrap();
        assert!(error.starts_with(&format!("error: unrecognized subcommand '{typo}'")));
        assert!(error.contains("Run 'tasklode help'"));
        if let Some(command) = suggestion {
            assert!(
                error.contains(&format!("Did you mean '{command}'?")),
                "{error}"
            );
        }
    }
}

#[test]
fn board_folder_is_restored_when_config_write_fails() {
    let repo = board_repo();
    let config = repo.0.join(".tasklode/config.yml");
    let before = fs::read(&config).unwrap();
    let name = "TL-1-sort-seeds.md";
    fs::write(repo.task(name), BOARD_TASK).unwrap();
    fs::write(config.with_extension("tasklode-tmp"), "occupied").unwrap();
    for args in [
        &["board", "move", "main", "docs/new"][..],
        &["board", "remove", "main", "--delete-files"][..],
    ] {
        assert!(!repo.run(args).status.success());
        assert_eq!(fs::read_to_string(repo.task(name)).unwrap(), BOARD_TASK);
        assert_eq!(fs::read(&config).unwrap(), before);
        assert!(!repo.0.join("docs/new").exists());
    }
}

#[test]
fn board_add_previews_without_writing_and_normalizes_folder() {
    let repo = board_repo();
    let config = repo.0.join(".tasklode/config.yml");
    let before = fs::read(&config).unwrap();
    fs::write(repo.0.join("ideas.yml"), "- title: Plant mint\n").unwrap();
    let args = [
        "board",
        "add",
        "herbs",
        "--folder",
        r"docs/\herbs\\",
        "--import",
        "ideas.yml",
        "--format",
        "yaml",
    ];
    let mut preview = args.to_vec();
    preview.push("--dry-run");
    assert_eq!(repo.json(&preview)["folder"], "docs/herbs");
    assert_eq!(fs::read(&config).unwrap(), before);
    assert!(!repo.0.join("docs/herbs").exists());
    assert_eq!(repo.json(&args)["folder"], "docs/herbs");
    assert!(repo.0.join("docs/herbs/TL-1-plant-mint.md").is_file());
    assert_eq!(&fs::read(&config).unwrap()[..before.len()], before);
    assert_eq!(
        fs::read_to_string(repo.0.join("ideas.yml")).unwrap(),
        "- title: Plant mint\n"
    );
}

#[test]
fn board_commands_use_local_settings_and_move_member_preferences_on_rename() {
    let repo = Repo::empty();
    let config = repo.0.join(".tasklode/config.yml");
    let preferences = repo.0.join(".tasklode/preferences");
    fs::create_dir_all(&preferences).unwrap();
    fs::write(
        &config,
        "statuses: [todo, done]
priorities: [normal]
areas: [Shared]
boards:
  - id: main
    path: main
  - id: support
    path: support
    areas: [Local]
    statuses: [incoming, in-progress, review]
    done_statuses: []
    priorities: [urgent]
    next: {columns: [incoming]}
    handoff: {status: review}
",
    )
    .unwrap();
    fs::write(
        repo.0.join(".tasklode/users.yml"),
        "users: [{id: '@sample', kind: human}]\n",
    )
    .unwrap();
    let file = preferences.join("sample.yml");
    fs::write(
        &file,
        "# Personal
home_board: support # home
default_view: {support: table, main: board}
board_sort: {support: priority}
table_sort: {support: title, main: '-due'}
hidden_columns: {support: [review]}
hidden_fields: {'table:support': [tags], 'board:support': [priority]}
unknown: [keep, me]
",
    )
    .unwrap();

    assert_eq!(
        repo.json(&["priority", "list", "--board", "support"])[0]["name"],
        "urgent"
    );
    repo.text(&["priority", "add", "routine", "--board", "support"]);
    assert_eq!(repo.json(&["priority", "list"])[0]["name"], "normal");
    let created = repo.json(&[
        "new",
        "--board",
        "support",
        "--title",
        "A request",
        "--area",
        "Local",
        "--priority",
        "urgent",
    ]);
    assert_eq!(created["id"], "TL-1");
    assert_eq!(
        repo.json(&["next", "--board", "support"])["status"],
        "incoming"
    );
    assert_eq!(
        repo.json(&["claim", "TL-1", "--as", "@sample"])["status"],
        "in-progress"
    );
    assert_eq!(
        repo.json(&[
            "handoff",
            "TL-1",
            "--as",
            "@sample",
            "--done",
            "Checked request"
        ])["status"],
        "review"
    );
    repo.text(&["board", "rename", "support", "requests"]);
    let settings = tasklode_core::Preferences::load(&repo.0, "@sample").unwrap();
    assert_eq!(settings.home_board, Some(Some("requests".into())));
    assert_eq!(settings.default_view["requests"], "table");
    assert_eq!(settings.default_view["main"], "board");
    assert!(!settings.default_view.contains_key("support"));
    assert_eq!(settings.board_sort["requests"], "priority");
    assert_eq!(settings.table_sort["requests"].as_deref(), Some("title"));
    assert_eq!(settings.hidden_columns["requests"], ["review"]);
    assert_eq!(settings.hidden_fields["table:requests"], ["tags"]);
    assert_eq!(settings.hidden_fields["board:requests"], ["priority"]);
    let prefs_text = fs::read_to_string(file).unwrap();
    assert!(prefs_text.starts_with("# Personal\nhome_board: requests # home\n"));
    assert!(prefs_text.ends_with("unknown: [keep, me]\n"));
}

#[test]
fn import_github_uses_local_json_and_registered_logins() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    repo.text(&["user", "add", "@sam", "--kind", "agent"]);
    let source = include_str!("fixtures/issues.json");
    let file = repo.0.join("issues.json");
    fs::write(&file, source).unwrap();
    let args = ["import", "issues.json", "--format", "github"];
    let preview = repo.json(&[&args[..], &["--dry-run"]].concat());
    assert_eq!(preview["columns"], json!({"todo":1,"done":1}));
    assert_eq!(preview["warnings"][0]["line"], 1);
    assert!(
        preview["warnings"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("@guest")
    );
    assert_eq!(fs::read_dir(repo.0.join(MAIN)).unwrap().count(), 0);
    assert_eq!(
        repo.json(&[&args[..], &["--dry-run", "--status", "review"]].concat())["columns"],
        json!({"review":2})
    );
    assert_eq!(repo.json(&args)["columns"], preview["columns"]);
    let mint = repo.json(&["show", "1"]);
    assert_eq!(mint["created"], "2025-05-04");
    assert_eq!(mint["assignees"], json!(["@sam"]));
    assert_eq!(mint["tags"], json!(["garden"]));
    assert_eq!(
        mint["body"],
        "Use a pot.\n\nGitHub #7: https://github.com/example/garden/issues/7"
    );
    assert_eq!(repo.json(&["show", "2"])["status"], "done");
    assert_eq!(repo.json(&args)["skipped"].as_array().unwrap().len(), 2);
    assert_eq!(fs::read_to_string(file).unwrap(), source);
}

#[test]
fn import_backlog_maps_only_dependencies_in_the_same_batch() {
    let repo = Repo::empty();
    repo.text(&["init", "--prefix", "AB"]);
    repo.text(&["user", "add", "@sam", "--kind", "agent"]);
    repo.text(&["new", "--title", "Earlier"]);
    let dir = repo.0.join("backlog/tasks");
    fs::create_dir_all(&dir).unwrap();
    let first = include_str!("fixtures/backlog/tasks/task-1.md");
    let second = include_str!("fixtures/backlog/tasks/task-2.md");
    fs::write(dir.join("task-1.md"), first).unwrap();
    fs::write(dir.join("task-2.md"), second).unwrap();
    fs::write(
        dir.join("task-9.md"),
        "---\nid: TASK-9\ntitle: Earlier\nstatus: To Do\n---\n",
    )
    .unwrap();
    let args = ["import", "backlog", "--format", "backlog-md"];
    let preview = repo.json(&[
        "import",
        "backlog/tasks",
        "--format",
        "backlog-md",
        "--dry-run",
    ]);
    assert_eq!(preview["columns"], json!({"in-progress":1,"done":1}));
    assert_eq!(preview["warnings"][0]["line"], 1);
    assert_eq!(preview["skipped"][0]["line"], 3);
    assert_eq!(fs::read_dir(repo.0.join(MAIN)).unwrap().count(), 1);
    assert_eq!(repo.json(&args)["columns"], preview["columns"]);
    let mint = repo.json(&["show", "2"]);
    assert_eq!(mint["created"], "2025-05-04");
    assert_eq!(mint["priority"], "high");
    assert_eq!(mint["tags"], json!(["garden"]));
    assert_eq!(mint["assignees"], json!(["@sam"]));
    assert_eq!(
        mint["body"],
        "\n## Description\n\nUse a pot.\n\n\nDependencies: TASK-9"
    );
    let text = fs::read_to_string(repo.task("AB-2-plant-mint.md")).unwrap();
    assert!(text.contains("\nblocked_by: [AB-3]\n"), "{text}");
    assert_eq!(repo.json(&args)["skipped"].as_array().unwrap().len(), 3);
    repo.text(&[
        "board",
        "add",
        "garden",
        "--folder",
        "garden",
        "--import",
        "backlog",
        "--format",
        "backlog-md",
    ]);
    let text = fs::read_to_string(repo.0.join("garden/AB-4-plant-mint.md")).unwrap();
    assert!(text.contains("\nblocked_by: [AB-5, AB-6]\n"), "{text}");
    assert_eq!(fs::read_to_string(dir.join("task-1.md")).unwrap(), first);
    assert_eq!(fs::read_to_string(dir.join("task-2.md")).unwrap(), second);
}

#[test]
fn backlog_keeps_failed_dependencies_in_the_body() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let dir = repo.0.join("tasks");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("task-1.md"),
        include_str!("fixtures/backlog/tasks/task-1.md"),
    )
    .unwrap();
    fs::write(
        dir.join("task-2.md"),
        include_str!("fixtures/backlog/tasks/task-2.md"),
    )
    .unwrap();
    fs::write(repo.task("TL-2-find-seeds.tasklode-tmp"), "occupied").unwrap();
    let out = repo.run(&["import", "tasks", "--format", "backlog-md", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let text = fs::read_to_string(repo.task("TL-1-plant-mint.md")).unwrap();
    assert!(text.ends_with("Dependencies: TASK-2, TASK-9"));
    assert!(!text.contains("blocked_by:"));
}

fn rule_repo(settings: &str) -> Repo {
    let repo = Repo::empty();
    repo.text(&["init"]);
    let path = repo.0.join(".tasklode/config.yml");
    let base = fs::read_to_string(&path).unwrap();
    fs::write(path, format!("{base}{settings}\n")).unwrap();
    fs::write(repo.task("sample.md"), "---\r\ntype: task\r\nid: TL-1\r\ntitle: Sample\r\ntask_status: todo # keep\r\ncreated: 2026-01-01\r\nextra: [a, b]\r\n---\r\nBody").unwrap();
    repo
}

#[test]
fn transition_rules_cover_moves_edits_claims_and_handoffs() {
    let repo = rule_repo("rules: {transitions: {todo: [review]}}");
    repo.text(&["user", "add", "@jo", "--kind", "agent"]);
    let path = repo.task("sample.md");
    let before = fs::read(&path).unwrap();
    for args in [
        &["move", "1", "--status", "done"][..],
        &["edit", "1", "--status", "done", "--body", "Changed"],
        &["next", "--claim", "--as", "@jo"],
        &["handoff", "1", "--as", "@jo", "--done", "Tested"],
    ] {
        let out = repo.command(args).arg("--json").output().unwrap();
        let message = json_error(&out, 1, "rule");
        assert!(message.contains("transitions") && message.contains("todo"));
        assert_eq!(fs::read(&path).unwrap(), before);
    }
    repo.text(&["move", "1", "--status", "review"]);
    let after = fs::read_to_string(path).unwrap();
    assert!(after.contains("task_status: review # keep\r\n"));
    assert!(after.contains("extra: [a, b]\r\n"));
    assert!(after.ends_with("---\r\nBody"));
}

#[test]
fn required_sections_use_the_body_being_saved() {
    let repo = rule_repo("rules: {required_sections: {done: [Proof of work]}}");
    let path = repo.task("sample.md");
    let before = fs::read(&path).unwrap();
    for body in [
        "## Proof of work\n  \n## Notes\nOther",
        "## Proof of work\n<!-- placeholder -->",
        "```\n## Proof of work\nTests\n```",
        "<!--\n## Proof of work\nTests\n-->",
    ] {
        let out = repo.run(&["edit", "1", "--status", "done", "--body", body, "--json"]);
        assert!(json_error(&out, 1, "rule").contains("Proof of work"));
        assert_eq!(fs::read(&path).unwrap(), before);
    }
    let body = "## Proof of work\r\nTests passed";
    repo.text(&["edit", "1", "--status", "done", "--body", body]);
    assert!(fs::read_to_string(path).unwrap().ends_with(body));
    repo.text(&["archive", "1"]);
    repo.text(&["restore", "1"]);
}

#[test]
fn human_only_requires_an_explicit_human() {
    let repo = rule_repo("rules: {human_only: [done]}");
    repo.text(&["user", "add", "@jo", "--kind", "agent"]);
    repo.text(&["user", "add", "@sam", "--kind", "human"]);
    for actor in [&[][..], &["--as", "@jo"]] {
        let out = repo
            .command(&["move", "1", "--status", "done", "--json"])
            .args(actor)
            .output()
            .unwrap();
        assert!(json_error(&out, 1, "rule").contains("human_only"));
    }
    repo.text(&["move", "1", "--status", "done", "--as", "@sam"]);
    repo.text(&["move", "1", "--status", "done", "--top"]);
}

#[test]
fn locked_board_allows_reads_and_another_board_can_override_defaults() {
    let repo = rule_repo(
        "  - id: other\n    path: other\n    locked: false\n    rules: {}\nlocked: true\nrules: {human_only: [done]}",
    );
    let path = repo.task("sample.md");
    let before = fs::read(&path).unwrap();
    repo.text(&["show", "1"]);
    for args in [
        &["move", "1", "--status", "todo"][..],
        &["edit", "1", "--body", "Changed"],
        &["archive", "1"],
        &["new", "--title", "Another"],
    ] {
        let out = repo.command(args).arg("--json").output().unwrap();
        assert!(json_error(&out, 1, "locked").contains("main"));
        assert_eq!(fs::read(&path).unwrap(), before);
    }
    repo.text(&["new", "--board", "other", "--title", "Other"]);
    repo.text(&["move", "2", "--status", "done"]);
}

#[test]
fn validate_rejects_unknown_rule_columns() {
    for rule in [
        "transitions: {bad: [todo]}",
        "transitions: {todo: [bad]}",
        "required_sections: {bad: [Notes]}",
        "human_only: [bad]",
    ] {
        let repo = rule_repo(&format!("rules: {{{rule}}}"));
        let out = repo.run(&["validate", "--json"]);
        json_error(&out, 1, "invalid");
        assert!(String::from_utf8_lossy(&out.stdout).contains("unknown column `bad`"));
    }
}

#[test]
fn import_checks_destination_before_writing_any_rows() {
    let repo = rule_repo("rules: {human_only: [done]}");
    fs::write(
        repo.0.join("tasks.csv"),
        "title,status\nFirst,todo\nSecond,done\n",
    )
    .unwrap();
    let out = repo.run(&["import", "tasks.csv", "--format", "csv", "--json"]);
    assert!(json_error(&out, 1, "rule").contains("human_only"));
    assert_eq!(fs::read_dir(repo.0.join(MAIN)).unwrap().count(), 1);
}

#[test]
fn start_gates_next_and_claim_and_scheduling_preserves_the_file() {
    let repo = Repo::empty();
    repo.text(&["init"]);
    repo.text(&["user", "add", "@sam", "--kind", "agent"]);
    repo.text(&["new", "--title", "Test reminder"]);
    let path = repo
        .0
        .join(repo.json(&["show", "TL-1"])["path"].as_str().unwrap());
    let original =
        fs::read_to_string(&path)
            .unwrap()
            .replacen("---\n", "---\ncustom: [a, b] # keep\n", 1);
    fs::write(&path, format!("{original}\nBody  \r\n")).unwrap();
    repo.text(&["edit", "1", "--start", "2999-01-01T10:00+02:00"]);
    for args in [
        vec!["next", "--json"],
        vec!["next", "--claim", "--as", "@sam", "--json"],
    ] {
        json_error(&repo.run(&args), 1, "no_work");
    }
    assert!(
        !repo
            .run(&["edit", "1", "--start", "2026-02-29"])
            .status
            .success()
    );
    repo.text(&["edit", "1", "--start", "2000-01-01"]);
    assert_eq!(repo.json(&["next"])["id"], "TL-1");
    repo.text(&[
        "schedule",
        "1",
        "--at",
        "2030-01-01T08:30Z",
        "--to",
        "in-progress",
        "--from",
        "todo",
    ]);
    let task = repo.json(&["schedule", "1", "--at", "2030-01-02", "--to", "done"]);
    assert_eq!(task["scheduled_moves"][0]["from"], "todo");
    assert_eq!(task["scheduled_moves"][1]["to"], "done");
    repo.text(&["schedule", "1", "--clear"]);
    repo.text(&["edit", "1", "--no-start"]);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("---\ncustom: [a, b] # keep\n"));
    assert!(text.ends_with("\nBody  \r\n"));
    assert!(!text.contains("scheduled_moves:") && !text.contains("start:"));
    fs::write(&path, text.replacen("---\n", "---\nstart: tomorrow\n", 1)).unwrap();
    let report = repo.run(&["validate", "--json"]);
    assert!(report.status.success());
    let result: Value = serde_json::from_slice(&report.stdout).unwrap();
    assert_eq!(result["ok"], true);
    assert!(
        result["problems"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["warning"] == true && p["error"].as_str().unwrap().contains("start"))
    );
}

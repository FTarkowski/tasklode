//! Board changes on a copy of `examples/demo`.

use std::fs;
use std::path::{Path, PathBuf};

use tasklode_core::{Config, Direction, NewStatus, NewTask, StatusPatch, WriteError};

struct Repo(PathBuf);

impl Repo {
    fn copy_of_demo(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("tasklode-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        copy(
            Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/demo")),
            &root,
        );
        Self(root)
    }
    fn config(&self) -> Config {
        Config::load(&self.0).unwrap()
    }
    fn ids(&self) -> Vec<String> {
        self.config().statuses.into_iter().map(|s| s.id).collect()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let dest = to.join(e.file_name());
        if e.path().is_dir() {
            copy(&e.path(), &dest);
        } else {
            fs::copy(e.path(), dest).unwrap();
        }
    }
}

#[test]
fn creates_a_task_file_with_the_next_id() {
    let repo = Repo::copy_of_demo("create");
    let task = NewTask {
        title: "Zażółć: new \"task\"".into(),
        status: "todo".into(),
        priority: Some("high".into()),
        assignees: vec!["@anna".into()],
        tags: vec!["ui".into(), " needs review ".into(), "".into()],
        due: Some("2026-12-24".into()),
        description: Some("Line one\n\nLine two".into()),
    };
    let created = repo.config().create_task(&repo.0, "main", &task).unwrap();
    // TL-6 is the invalid file, so the next free number is 7.
    assert_eq!(created.id, "TL-7");
    assert_eq!(
        created.path,
        ".tasklode/boards/main/TL-7-zazolc-new-task.md"
    );
    let text = fs::read_to_string(repo.0.join(&created.path)).unwrap();
    assert!(text.starts_with(
        "---\ntype: task\nid: TL-7\ntitle: \"Zażółć: new \\\"task\\\"\"\ntask_status: todo\n"
    ));
    assert!(
        text.contains("tags: [ui, needs review]\n")
            && text.ends_with("## Description\n\nLine one\n\nLine two\n")
    );
    let board = repo.config().load_board(&repo.0, "main").unwrap();
    let card = board.cards.iter().find(|c| c.id == "TL-7").unwrap();
    assert_eq!(card.title, "Zażółć: new \"task\"");

    for bad in [
        NewTask {
            title: " ".into(),
            status: "todo".into(),
            ..Default::default()
        },
        NewTask {
            title: "x".into(),
            status: "later".into(),
            ..Default::default()
        },
        NewTask {
            title: "x".into(),
            status: "todo".into(),
            priority: Some("urgent".into()),
            ..Default::default()
        },
        NewTask {
            title: "x".into(),
            status: "todo".into(),
            assignees: vec!["@ghost".into()],
            ..Default::default()
        },
        NewTask {
            title: "x".into(),
            status: "todo".into(),
            due: Some("tomorrow".into()),
            ..Default::default()
        },
    ] {
        assert!(
            matches!(
                repo.config().create_task(&repo.0, "main", &bad),
                Err(WriteError::Invalid(_))
            ),
            "{bad:?}"
        );
    }
}

#[test]
fn archives_a_column_and_hides_it_from_the_board() {
    let repo = Repo::copy_of_demo("archive");
    assert_eq!(
        repo.config()
            .archive_column(&repo.0, "main", "todo")
            .unwrap(),
        2
    );
    let board = repo.config().load_board(&repo.0, "main").unwrap();
    assert!(board.cards.iter().all(|c| c.status != "todo"));
    let text = fs::read_to_string(repo.0.join(".tasklode/boards/main/TL-5-dark-mode.md")).unwrap();
    assert!(text.ends_with("created: 2026-12-09\narchived: true\n---\n"));
    // Archived IDs stay taken.
    let next = repo.config().create_task(
        &repo.0,
        "main",
        &NewTask {
            title: "x".into(),
            status: "done".into(),
            ..Default::default()
        },
    );
    assert_eq!(next.unwrap().id, "TL-7");
}

#[test]
fn adds_moves_limits_and_deletes_columns() {
    let repo = Repo::copy_of_demo("columns");
    let new: NewStatus =
        serde_json::from_str(r#"{"id": "blocked", "name": "Blocked", "color": "red"}"#).unwrap();
    Config::add_status(&repo.0, &new).unwrap();
    assert_eq!(
        repo.ids(),
        ["todo", "in-progress", "review", "done", "blocked"]
    );
    assert!(Config::add_status(&repo.0, &new).is_err());
    let bad: NewStatus = serde_json::from_str(r#"{"id": "Bad Id"}"#).unwrap();
    assert!(Config::add_status(&repo.0, &bad).is_err());
    assert!(serde_json::from_str::<NewStatus>(r#"{"id": "x", "oops": 1}"#).is_err());

    Config::move_status(&repo.0, "blocked", Direction::Left).unwrap();
    assert_eq!(
        repo.ids(),
        ["todo", "in-progress", "review", "blocked", "done"]
    );
    assert!(Config::move_status(&repo.0, "todo", Direction::Left).is_err());

    let limit: StatusPatch = serde_json::from_str(r#"{"limit": 3}"#).unwrap();
    Config::update_status(&repo.0, "in-progress", &limit).unwrap();
    assert_eq!(repo.config().statuses[1].limit, Some(3));
    assert!(
        Config::update_status(
            &repo.0,
            "todo",
            &serde_json::from_str(r#"{"limit": 0}"#).unwrap()
        )
        .is_err()
    );

    // In use: refused. Empty: removed.
    assert!(
        matches!(Config::delete_status(&repo.0, "todo"), Err(WriteError::Refused(m)) if m.contains("2 task"))
    );
    Config::delete_status(&repo.0, "blocked").unwrap();
    assert_eq!(repo.ids(), ["todo", "in-progress", "review", "done"]);
}

#[test]
fn moves_cards_between_and_within_columns() {
    let repo = Repo::copy_of_demo("move");
    let order = |status: &str| -> Vec<String> {
        let board = repo.config().load_board(&repo.0, "main").unwrap();
        board
            .cards
            .into_iter()
            .filter(|c| c.status == status)
            .map(|c| c.id)
            .collect()
    };
    assert_eq!(order("todo"), ["TL-3", "TL-5"]);
    let before =
        fs::read_to_string(repo.0.join(".tasklode/boards/main/TL-2-login-form.md")).unwrap();

    // TL-2 (in-progress, has a rank) goes to the top of todo.
    repo.config()
        .move_card(&repo.0, "main", "TL-2", "todo", Some("TL-3"))
        .unwrap();
    assert_eq!(order("todo"), ["TL-2", "TL-3", "TL-5"]);
    assert!(order("in-progress").is_empty());
    let after =
        fs::read_to_string(repo.0.join(".tasklode/boards/main/TL-2-login-form.md")).unwrap();
    // Only task_status and rank change and updated is added; the rest is untouched.
    let without_updated: String = after
        .split_inclusive('\n')
        .filter(|l| !l.starts_with("updated: "))
        .collect();
    let rank = after.lines().find(|l| l.starts_with("rank: ")).unwrap();
    let expected = before
        .replace("task_status: in-progress\n", "task_status: todo\n")
        .replace("rank: \"0|i00000\"", rank);
    assert_eq!(without_updated, expected);
    assert!(after.contains("\nupdated: \""));
    let body = |t: &str| t.split_once("\n---\n").unwrap().1.to_owned();
    assert_eq!(body(&before), body(&after));

    // Reorder inside the column, then to the end.
    repo.config()
        .move_card(&repo.0, "main", "TL-5", "todo", Some("TL-2"))
        .unwrap();
    assert_eq!(order("todo"), ["TL-5", "TL-2", "TL-3"]);
    repo.config()
        .move_card(&repo.0, "main", "TL-5", "todo", None)
        .unwrap();
    assert_eq!(order("todo"), ["TL-2", "TL-3", "TL-5"]);

    for (id, status, before) in [
        ("TL-9", "todo", None),
        ("TL-5", "later", None),
        ("TL-5", "todo", Some("TL-1")),
    ] {
        assert!(
            repo.config()
                .move_card(&repo.0, "main", id, status, before)
                .is_err()
        );
    }
}

#[test]
fn edits_only_the_requested_task_fields_and_updated() {
    let repo = Repo::copy_of_demo("edit");
    let relative = ".tasklode/boards/main/TL-30-original.md";
    let path = repo.0.join(relative);
    let original = "---\ntype: task\nid: TL-30\ntitle: Original  # title comment\n\nextra: 'keep: this'\ntask_status: todo\nassignees: [\"@anna\"] # flow\ntags: # block\n  - ui\npriority: high  # priority comment\ndue: 2026-12-24\ncreated: 2026-12-10\nupdated: 2026-12-10T00:00:00Z\n---\n\n## Description\n\nOld body";
    fs::write(&path, original).unwrap();
    let config = repo.config();
    let task = config.task_details(&repo.0, "main", "TL-30").unwrap();
    assert_eq!(task.card.path, relative);
    assert_eq!(task.created, "2026-12-10");
    assert_eq!(task.body, "\n## Description\n\nOld body");
    let patch = |version: &str, fields: serde_json::Value| {
        let patch =
            serde_json::from_value(serde_json::json!({ "version": version, "fields": fields }))
                .unwrap();
        config.edit_task(&repo.0, "main", "TL-30", &patch)
    };
    let edited = patch(&task.version, serde_json::json!({ "title": "New title" })).unwrap();
    let after_title = original
        .replace("title: Original", "title: New title")
        .replace(
            "2026-12-10T00:00:00Z",
            &format!("\"{}\"", edited.updated.as_deref().unwrap()),
        );
    assert_eq!(fs::read_to_string(&path).unwrap(), after_title);
    assert_eq!(edited.card.path, relative);
    assert_ne!(edited.version, task.version);
    assert!(matches!(
        patch(&task.version, serde_json::json!({ "title": "Stale" })),
        Err(WriteError::Conflict)
    ));

    let lists = patch(
        &edited.version,
        serde_json::json!({
            "assignees": ["@anna", "@coder-bot"],
            "tags": ["needs review", "two, three"]
        }),
    )
    .unwrap();
    let after_lists = after_title
        .replace(r#"["@anna"]"#, r#"["@anna", "@coder-bot"]"#)
        .replace("  - ui\n", "  - needs review\n  - \"two, three\"\n")
        .replace(
            edited.updated.as_deref().unwrap(),
            lists.updated.as_deref().unwrap(),
        );
    assert_eq!(fs::read_to_string(&path).unwrap(), after_lists);

    let cleared = patch(
        &lists.version,
        serde_json::json!({ "tags": [], "priority": null, "due": null }),
    )
    .unwrap();
    let after_clear = after_lists
        .replace(
            "tags: # block\n  - needs review\n  - \"two, three\"\n",
            "tags: [] # block\n",
        )
        .replace(
            "priority: high  # priority comment\n",
            "  # priority comment\n",
        )
        .replace("due: 2026-12-24\n", "")
        .replace(
            lists.updated.as_deref().unwrap(),
            cleared.updated.as_deref().unwrap(),
        );
    assert_eq!(fs::read_to_string(&path).unwrap(), after_clear);
    let unchanged = patch(
        &cleared.version,
        serde_json::json!({ "title": "New title", "priority": null }),
    )
    .unwrap();
    assert_eq!(unchanged.version, cleared.version);

    let added = patch(
        &cleared.version,
        serde_json::json!({ "due": "2026-12-31", "status": "done" }),
    )
    .unwrap();
    let after_add = after_clear
        .replace("task_status: todo", "task_status: done")
        .replace("\n---\n", "\ndue: 2026-12-31\n---\n")
        .replace(
            cleared.updated.as_deref().unwrap(),
            added.updated.as_deref().unwrap(),
        );
    assert_eq!(fs::read_to_string(&path).unwrap(), after_add);
}

#[test]
fn body_replacement_preserves_frontmatter_and_line_endings() {
    let repo = Repo::copy_of_demo("edit-body");
    let path = repo.0.join(".tasklode/boards/main/TL-30-body.md");
    let prefix = "\u{feff}---\r\ntype: task\r\nid: TL-30\r\ntitle: Body # keep\r\nunknown: {a: b}\r\ntask_status: todo\r\ncreated: 2026-12-10\r\nupdated: 2026-12-10T00:00:00Z # keep\r\n---\r\n";
    let old_body = "\r\nOld line\r\n\r\n---\r\n";
    fs::write(&path, format!("{prefix}{old_body}")).unwrap();
    let config = repo.config();
    let task = config.task_details(&repo.0, "main", "TL-30").unwrap();
    assert_eq!(task.body, old_body);

    let patch = serde_json::from_value(serde_json::json!({
        "version": task.version,
        "body": "  New line\n\nLast line  "
    }))
    .unwrap();
    let edited = config.edit_task(&repo.0, "main", "TL-30", &patch).unwrap();
    assert_eq!(edited.body, "  New line\r\n\r\nLast line  ");
    let expected = prefix.replace(
        "2026-12-10T00:00:00Z",
        &format!("\"{}\"", edited.updated.as_deref().unwrap()),
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), expected + &edited.body);
}

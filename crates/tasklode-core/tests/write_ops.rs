//! Board changes on a copy of `examples/demo`.

use std::fs;
use std::path::{Path, PathBuf};

use tasklode_core::{
    CardPosition, Config, Direction, NewNote, NewStatus, NewTask, StatusPatch, WriteError,
    board_fingerprint,
};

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
fn board_version_matches_task_details_after_a_body_only_edit() {
    let repo = Repo::copy_of_demo("board-version");
    let config = repo.config();
    let board_card = || {
        config
            .load_board(&repo.0, "main")
            .unwrap()
            .cards
            .into_iter()
            .find(|card| card.id == "TL-2")
            .unwrap()
    };
    let before = board_card();
    let path = repo.0.join(&before.path);
    let mut text = fs::read_to_string(&path).unwrap();
    text.push_str("\nAdditional context.\n");
    fs::write(&path, text).unwrap();
    let after = board_card();
    let details = config.task_details(&repo.0, "main", "TL-2").unwrap();

    assert_eq!(before.updated, after.updated);
    assert_ne!(before.version, after.version);
    assert_eq!(after.version, details.card.version);
    assert_eq!(
        serde_json::to_value(&after).unwrap()["version"],
        after.version
    );
}

#[test]
fn appends_notes_without_rewriting_other_bytes() {
    let repo = Repo::copy_of_demo("append-note");
    let path = repo.0.join(".tasklode/boards/main/TL-7-test.md");
    let users = repo.0.join(".tasklode/users.yml");
    fs::write(&users, "users:\n  - {id: '@bot', kind: agent}\n  - {id: '@river', kind: human}\n  - {id: '@sky', kind: human}\n").unwrap();
    let frontmatter = "\u{feff}---\r\ntype: task\r\n# Keep this\r\nid: TL-7\r\ncustom: { nested: true }\r\ntitle: Testing\r\ntask_status: todo\r\ncreated: 2026-12-10\r\nupdated: 2026-12-10 # Keep this too\r\n---";
    let body = "\r\n\r\n## Description\n\n🌱\n\n<!--\n## Notes\n-->\n\n```md\n## Notes\n```\n\n## Notes\r\n\r\n- 2026-12-10 @bot: Original  \r\n\r\n## Proof of work\n\nKeep this last line";
    let initial = format!("{frontmatter}{body}");
    fs::write(&path, &initial).unwrap();
    let config = repo.config();
    let mut note = NewNote {
        version: config
            .task_details(&repo.0, "main", "TL-7")
            .unwrap()
            .card
            .version,
        text: "One more thing".into(),
        author: None,
    };
    let result = config.add_note(&repo.0, "main", "TL-7", &note).unwrap();
    let updated = result.card.updated.as_deref().unwrap();
    let expected = initial
        .replace("updated: 2026-12-10", &format!("updated: \"{updated}\""))
        .replace(
            "Original  \r\n",
            &format!(
                "Original  \r\n- {} @river: One more thing\r\n",
                &updated[..10]
            ),
        );
    assert_eq!(fs::read_to_string(&path).unwrap(), expected);
    let details = serde_json::to_value(&result).unwrap();
    let start = details["notes"]["content_start"].as_u64().unwrap() as usize;
    let end = details["notes"]["end"].as_u64().unwrap() as usize;
    let utf16: Vec<_> = result.body.encode_utf16().collect();
    assert_eq!(
        String::from_utf16(&utf16[start..end]).unwrap(),
        format!(
            "\r\n- 2026-12-10 @bot: Original  \r\n- {} @river: One more thing\r\n\r\n",
            &updated[..10]
        )
    );
    assert!(matches!(
        config.add_note(&repo.0, "main", "TL-7", &note),
        Err(WriteError::Conflict(_))
    ));
    note.version = result.card.version;
    for (author, text) in [
        (Some("@unknown"), "Test".into()),
        (None, " ".into()),
        (None, "one\ntwo".into()),
        (None, "a".repeat(501)),
    ] {
        note.author = author.map(str::to_owned);
        note.text = text;
        assert!(matches!(
            config.add_note(&repo.0, "main", "TL-7", &note),
            Err(WriteError::Invalid(_))
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
    }

    fs::remove_file(users).unwrap();
    let initial = format!("{frontmatter}\r\nNo trailing newline");
    fs::write(&path, &initial).unwrap();
    note.version = config
        .task_details(&repo.0, "main", "TL-7")
        .unwrap()
        .card
        .version;
    note.text = "🌱".repeat(500);
    let result = config.add_note(&repo.0, "main", "TL-7", &note).unwrap();
    let updated = result.card.updated.as_deref().unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        format!(
            "{}\r\n\r\n## Notes\r\n\r\n- {} @me: {}\r\n",
            initial.replace("updated: 2026-12-10", &format!("updated: \"{updated}\"")),
            &updated[..10],
            note.text
        )
    );
}

#[test]
fn changing_the_id_prefix_leaves_existing_tasks_and_continues_numbering() {
    let repo = Repo::copy_of_demo("id-prefix");
    let before = fs::read_to_string(repo.0.join(".tasklode/config.yml")).unwrap();
    let task_path = repo.0.join(".tasklode/boards/main/TL-24.md");
    let task = "---\ntype: task\nid: TL-24\ntitle: Previous task\ntask_status: todo\ncreated: 2026-01-01\n---\n\nKeep this.";
    fs::create_dir_all(task_path.parent().unwrap()).unwrap();
    fs::write(&task_path, task).unwrap();

    for invalid in ["", "abc", "5ABC", "A-B", "ABCDEFGHIJK"] {
        assert!(matches!(
            Config::set_id_prefix(&repo.0, invalid),
            Err(WriteError::Invalid(_))
        ));
        assert_eq!(
            fs::read_to_string(repo.0.join(".tasklode/config.yml")).unwrap(),
            before
        );
    }
    Config::set_id_prefix(&repo.0, "OPS2").unwrap();
    assert_eq!(
        fs::read_to_string(repo.0.join(".tasklode/config.yml")).unwrap(),
        before.replace("id_prefix: TL", "id_prefix: OPS2")
    );
    let config = repo.config();
    assert_eq!(config.id_prefix, "OPS2");
    let created = config
        .create_task(
            &repo.0,
            "main",
            &NewTask {
                title: "Next task".into(),
                status: "todo".into(),
                ..NewTask::default()
            },
        )
        .unwrap();
    assert_eq!(created.id, "OPS2-25");
    assert_eq!(
        config
            .resolve_task_id(&repo.0, "main", "#24", false)
            .unwrap(),
        "TL-24"
    );
    assert_eq!(fs::read_to_string(task_path).unwrap(), task);
}

#[test]
fn creates_a_task_file_with_the_next_id() {
    let repo = Repo::copy_of_demo("create");
    let task = NewTask {
        title: "Zażółć: new \"task\"".into(),
        status: "todo".into(),
        priority: Some("high".into()),
        area: None,
        assignees: vec!["@anna".into()],
        tags: vec!["ui".into(), " needs review ".into(), "".into()],
        due: Some("2026-12-24".into()),
        description: Some("Line one\n\nLine two".into()),
        body: None,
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
    assert!(text.contains("created: 2026-12-09\narchived: true\nupdated: \""));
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
fn archives_only_the_requested_task_and_preserves_its_bytes() {
    let repo = Repo::copy_of_demo("archive-task");
    let path = repo.0.join(".tasklode/boards/main/TL-30-example.md");
    let original = "\u{feff}---\r\ntype: task\r\nid: TL-30\r\ntitle: Example # keep\r\nunknown: {a: b}\r\ntask_status: todo\r\narchived: false # keep\r\ncreated: 2026-12-10\r\nupdated: 2026-12-10T00:00:00Z # keep\r\n---\r\n\r\nBody without a final newline";
    fs::write(&path, original).unwrap();
    let config = repo.config();

    let temp_path = path.with_extension("tasklode-tmp");
    fs::write(&temp_path, "already in use").unwrap();
    assert!(matches!(
        config.archive_task(&repo.0, "main", "TL-30"),
        Err(WriteError::Busy(_))
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    assert_eq!(fs::read_to_string(&temp_path).unwrap(), "already in use");
    fs::OpenOptions::new()
        .write(true)
        .open(&temp_path)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();

    config.archive_task(&repo.0, "main", "TL-30").unwrap();

    assert_eq!(fs::read_to_string(&temp_path).unwrap(), "already in use");
    assert!(
        !path
            .with_extension("tasklode-recovery-1.tasklode-tmp")
            .exists()
    );
    let archived = fs::read_to_string(&path).unwrap();
    let (_, updated) = archived.split_once("\r\nupdated: \"").unwrap();
    let (date, _) = updated.split_once("\" # keep\r\n").unwrap();
    assert!(date.contains('T') && date.ends_with('Z'));
    assert_eq!(
        archived,
        original
            .replace("archived: false", "archived: true")
            .replace("2026-12-10T00:00:00Z", &format!("\"{date}\""))
    );
    let board = config.load_board(&repo.0, "main").unwrap();
    assert!(!board.cards.iter().any(|card| card.id == "TL-30"));
    assert!(
        board
            .cards
            .iter()
            .any(|card| card.id == "TL-3" && card.status == "todo")
    );
    assert!(matches!(
        config.archive_task(&repo.0, "main", "TL-30"),
        Err(WriteError::NotFound(_))
    ));
}

#[test]
fn restores_only_the_requested_task_and_preserves_its_bytes() {
    let repo = Repo::copy_of_demo("restore");
    let path = repo.0.join(".tasklode/boards/main/TL-30-example.md");
    let original = "\u{feff}---\r\ntype: task\r\nid: TL-30\r\ntitle: Example # keep\r\nunknown: {archived: true}\r\ntask_status: review\r\n# Keep this note\r\narchived: true\r\ncreated: 2026-12-10\r\nupdated: 2026-12-10T00:00:00+01:00 # keep\r\n---\r\n\r\narchived: true in the body";
    fs::write(&path, original).unwrap();
    let config = repo.config();

    let archived = config
        .load_board_with_archive_state(&repo.0, "main", true)
        .unwrap();
    assert_eq!(archived.cards.len(), 1);
    assert_eq!(archived.cards[0].id, "TL-30");
    assert_eq!(
        archived.cards[0].updated.as_deref(),
        Some("2026-12-10T00:00:00+01:00")
    );
    let fingerprint = board_fingerprint(&repo.0);
    assert_eq!(
        config.restore_task(&repo.0, "main", "TL-30").unwrap(),
        "review"
    );
    assert_ne!(board_fingerprint(&repo.0), fingerprint);

    let board = config.load_board(&repo.0, "main").unwrap();
    assert_eq!(board.archived_count, 0);
    let restored = board.cards.iter().find(|c| c.id == "TL-30").unwrap();
    let updated = restored.updated.as_deref().unwrap();
    assert!(updated.contains('T') && updated.ends_with('Z'));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        original
            .replace("archived: true\r\n", "")
            .replace("2026-12-10T00:00:00+01:00", &format!("\"{updated}\""))
    );
    for id in ["TL-30", "TL-404"] {
        assert!(matches!(
            config.restore_task(&repo.0, "main", id),
            Err(WriteError::NotFound(_))
        ));
    }
}

#[test]
fn fingerprints_file_changes_including_adopted_boards() {
    let repo = Repo::copy_of_demo("fingerprint");
    let fingerprint = || board_fingerprint(&repo.0);
    let first = fingerprint();
    assert_eq!(fingerprint(), first);
    let task = repo.0.join(".tasklode/boards/main/TL-3-password-reset.md");
    let original = fs::read_to_string(&task).unwrap();
    let updated = original.replace("task_status: todo", "task_status: done");
    assert_ne!(updated, original);
    fs::write(&task, updated).unwrap();
    let file = fs::OpenOptions::new().write(true).open(&task).unwrap();
    file.set_times(fs::FileTimes::new().set_modified(std::time::UNIX_EPOCH))
        .unwrap();
    let edited = fingerprint();
    assert_ne!(edited, first);
    fs::write(task.with_extension("tasklode-tmp"), "temporary file").unwrap();
    assert_eq!(fingerprint(), edited);
    fs::write(
        repo.0.join(".tasklode/boards/main/TL-30-example.md"),
        "---\ntype: task\nid: TL-30\ntitle: Example\ntask_status: todo\ncreated: 2026-12-10\n---\n",
    )
    .unwrap();
    let added = fingerprint();
    assert_ne!(added, edited);

    let config = repo.0.join(".tasklode/config.yml");
    fs::write(
        &config,
        "statuses: [todo]\nboards: [{ id: other, path: notes }]\n",
    )
    .unwrap();
    fs::create_dir(repo.0.join("notes")).unwrap();
    let adopted = fingerprint();
    assert_ne!(adopted, added);
    fs::write(repo.0.join("notes/example.md"), "# Example\n").unwrap();
    let adopted_changed = fingerprint();
    assert_ne!(adopted_changed, adopted);
    fs::write(&config, "invalid config: [").unwrap();
    assert_ne!(fingerprint(), adopted_changed);
    let invalid = fingerprint();
    fs::write(repo.0.join(".tasklode/users.yml"), "users: []\n").unwrap();
    assert_ne!(fingerprint(), invalid);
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
        .move_card(
            &repo.0,
            "main",
            "TL-2",
            "todo",
            CardPosition::Before("TL-3"),
        )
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
        .move_card(
            &repo.0,
            "main",
            "TL-5",
            "todo",
            CardPosition::Before("TL-2"),
        )
        .unwrap();
    assert_eq!(order("todo"), ["TL-5", "TL-2", "TL-3"]);
    repo.config()
        .move_card(&repo.0, "main", "TL-5", "todo", CardPosition::Bottom)
        .unwrap();
    assert_eq!(order("todo"), ["TL-2", "TL-3", "TL-5"]);

    for (id, status, before) in [
        ("TL-9", "todo", CardPosition::Bottom),
        ("TL-5", "later", CardPosition::Bottom),
        ("TL-5", "todo", CardPosition::Before("TL-1")),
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
    let edited = patch(
        &task.card.version,
        serde_json::json!({ "title": "New title" }),
    )
    .unwrap();
    let after_title = original
        .replace("title: Original", "title: New title")
        .replace(
            "2026-12-10T00:00:00Z",
            &format!("\"{}\"", edited.card.updated.as_deref().unwrap()),
        );
    assert_eq!(fs::read_to_string(&path).unwrap(), after_title);
    assert_eq!(edited.card.path, relative);
    assert_ne!(edited.card.version, task.card.version);
    assert!(matches!(
        patch(&task.card.version, serde_json::json!({ "title": "Stale" })),
        Err(WriteError::Conflict(_))
    ));

    let lists = patch(
        &edited.card.version,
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
            edited.card.updated.as_deref().unwrap(),
            lists.card.updated.as_deref().unwrap(),
        );
    assert_eq!(fs::read_to_string(&path).unwrap(), after_lists);

    let cleared = patch(
        &lists.card.version,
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
            lists.card.updated.as_deref().unwrap(),
            cleared.card.updated.as_deref().unwrap(),
        );
    assert_eq!(fs::read_to_string(&path).unwrap(), after_clear);
    let unchanged = patch(
        &cleared.card.version,
        serde_json::json!({ "title": "New title", "priority": null }),
    )
    .unwrap();
    assert_eq!(unchanged.card.version, cleared.card.version);

    let added = patch(
        &cleared.card.version,
        serde_json::json!({ "due": "2026-12-31", "status": "done" }),
    )
    .unwrap();
    let after_add = after_clear
        .replace("task_status: todo", "task_status: done")
        .replace("\n---\n", "\ndue: 2026-12-31\n---\n")
        .replace(
            cleared.card.updated.as_deref().unwrap(),
            added.card.updated.as_deref().unwrap(),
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
        "version": task.card.version,
        "body": "  New line\n\nLast line  "
    }))
    .unwrap();
    let edited = config.edit_task(&repo.0, "main", "TL-30", &patch).unwrap();
    assert_eq!(edited.body, "  New line\r\n\r\nLast line  ");
    let expected = prefix.replace(
        "2026-12-10T00:00:00Z",
        &format!("\"{}\"", edited.card.updated.as_deref().unwrap()),
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), expected + &edited.body);
}

#[test]
fn copies_tasks_with_unique_titles_and_preserves_markdown_bytes() {
    let repo = Repo::copy_of_demo("copy");
    let source = repo.0.join(".tasklode/boards/main/TL-7-original.md");
    let body = "\r\n## Notes\r\n\r\nText with trailing spaces  \r\n```\r\n---\r\n```";
    let original = format!(
        "\u{feff}---\r\ntype: task\r\nid: TL-7\r\ntitle: Original\r\ncustom: [one, two] # keep\r\ntask_status: todo\r\ntags: [demo]\r\nrank: f\r\ncreated: 2026-01-01\r\nupdated: 2026-01-02\r\nupdated_by: \"@anna\"\r\n---\r\n{body}"
    );
    fs::write(&source, &original).unwrap();
    let config = repo.config();
    let leftover = source.with_file_name("TL-8-original-copy.tasklode-tmp");
    fs::write(&leftover, "interrupted copy").unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&leftover)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();

    for (status, title) in [
        ("todo", "Original - Copy"),
        ("todo", "Original - Copy (2)"),
        ("todo", "Original - Copy (3)"),
        ("done", "Original - Copy"),
    ] {
        let copy = config.copy_task(&repo.0, "main", "TL-7", status).unwrap();
        let text = fs::read_to_string(repo.0.join(&copy.path)).unwrap();
        let details = config.task_details(&repo.0, "main", &copy.id).unwrap();
        assert_eq!(details.card.title, title);
        assert_eq!(details.card.status, status);
        assert_eq!(details.body, body);
        let yaml_title = if title.contains('(') {
            format!("{title:?}")
        } else {
            title.into()
        };
        assert_eq!(
            text,
            format!(
                "\u{feff}---\r\ntype: task\r\nid: {}\r\ntitle: {}\r\ncustom: [one, two] # keep\r\ntask_status: {status}\r\ntags: [demo]\r\ncreated: {}\r\n---\r\n{body}",
                copy.id, yaml_title, details.created
            )
        );
    }
    assert_eq!(fs::read_to_string(leftover).unwrap(), "interrupted copy");
    assert_eq!(fs::read_to_string(source).unwrap(), original);
    assert!(
        config
            .copy_task(&repo.0, "main", "TL-7", "missing")
            .is_err()
    );
}

#[test]
fn rejects_a_title_already_used_in_the_destination_column() {
    let repo = Repo::copy_of_demo("duplicate-title");
    let config = repo.config();
    let task = |title: &str, status: &str| NewTask {
        title: title.into(),
        status: status.into(),
        ..Default::default()
    };
    let source = config
        .create_task(&repo.0, "main", &task("Source", "todo"))
        .unwrap();
    config
        .create_task(&repo.0, "main", &task("Existing", "todo"))
        .unwrap();
    let path = repo.0.join(&source.path);
    let bytes = fs::read(&path).unwrap();
    let version = config
        .task_details(&repo.0, "main", &source.id)
        .unwrap()
        .card
        .version;
    let patch = |status: Option<&str>| tasklode_core::TaskPatch {
        version: version.clone(),
        fields: Some(tasklode_core::TaskFields {
            title: Some("Existing".into()),
            status: status.map(str::to_owned),
            ..Default::default()
        }),
        body: None,
    };
    assert!(matches!(
        config.edit_task(&repo.0, "main", &source.id, &patch(None)),
        Err(WriteError::Invalid(message)) if message.contains("already exists")
    ));
    assert_eq!(fs::read(path).unwrap(), bytes);
    let renamed = config
        .edit_task(&repo.0, "main", &source.id, &patch(Some("done")))
        .unwrap();
    assert_eq!(renamed.card.title, "Existing");
    assert_eq!(renamed.card.status, "done");
}

#[test]
fn creates_and_edits_task_areas_without_reformatting_the_file() {
    let repo = Repo::copy_of_demo("areas");
    let config_path = repo.0.join(".tasklode/config.yml");
    let original_config = fs::read_to_string(&config_path).unwrap();
    fs::write(
        &config_path,
        format!("{original_config}\nareas: [Platform, Website]\n"),
    )
    .unwrap();
    let config = repo.config();
    let task = NewTask {
        title: "Illustrative task".into(),
        status: "todo".into(),
        area: Some("Platform".into()),
        body: Some("\r\nBody bytes  \r\n".into()),
        ..Default::default()
    };
    let created = config.create_task(&repo.0, "main", &task).unwrap();
    let path = repo.0.join(&created.path);
    let initial = fs::read_to_string(&path).unwrap().replace(
        "task_area: Platform\n",
        "custom: [one, two] # keep\ntask_area: Platform\n",
    );
    fs::write(&path, &initial).unwrap();
    assert!(initial.contains("custom: [one, two] # keep\ntask_area: Platform\n"));
    let patch = |area: Option<&str>| tasklode_core::TaskPatch {
        version: config
            .task_details(&repo.0, "main", &created.id)
            .unwrap()
            .card
            .version,
        fields: Some(tasklode_core::TaskFields {
            area: Some(area.map(str::to_owned)),
            ..Default::default()
        }),
        body: None,
    };
    assert!(
        config
            .edit_task(&repo.0, "main", &created.id, &patch(Some("Unknown")))
            .is_err()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), initial);
    for area in [Some("Website"), None] {
        let details = config
            .edit_task(&repo.0, "main", &created.id, &patch(area))
            .unwrap();
        assert_eq!(details.card.area.as_deref(), area);
        let text = fs::read_to_string(&path).unwrap();
        let file = tasklode_core::TaskFile::parse(&text).unwrap();
        let frontage = file
            .frontmatter()
            .lines()
            .filter(|line| !line.starts_with("updated:"))
            .collect::<Vec<_>>()
            .join("\n");
        let replacement = area.map_or_else(String::new, |area| format!("task_area: {area}\n"));
        let expected = initial.replace("task_area: Platform\n", &replacement);
        assert_eq!(
            frontage,
            tasklode_core::TaskFile::parse(&expected)
                .unwrap()
                .frontmatter()
                .trim_end()
        );
        assert_eq!(file.body(), task.body.as_deref().unwrap());
    }
}

#[test]
fn claim_checks_its_snapshot_before_writing_status_and_assignees() {
    let repo = Repo::copy_of_demo("stale-claim");
    let config = repo.config().with_actor(&repo.0, Some("@anna")).unwrap();
    let card = config.resolve_task(&repo.0, "main", "3", false).unwrap();
    let path = repo.0.join(&card.path);
    let mut changed = fs::read_to_string(&path).unwrap();
    changed.push_str("\nNew text added by another writer.\n");
    fs::write(&path, &changed).unwrap();
    assert!(matches!(
        config.claim_task(&repo.0, "main", &card),
        Err(WriteError::ClaimConflict(_))
    ));
    assert_eq!(fs::read_to_string(path).unwrap(), changed);
}

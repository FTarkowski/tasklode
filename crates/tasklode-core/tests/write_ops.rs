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

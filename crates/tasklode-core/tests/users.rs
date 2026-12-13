use std::fs;

use tasklode_core::{
    Config, NewUser, UserKind, UserPatch, WriteError, add_user, list_users, update_user,
};

const USERS: &str = ".tasklode/users.yml";
const FIRST: &str = "first/TL-1.md";
const SECOND: &str = "second/TL-2.md";

struct Repo(std::path::PathBuf);

impl Repo {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("tasklode-users-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let repo = Self(root);
        repo.write(".tasklode/config.yml",
            "statuses: [todo]\nboards:\n  - id: main\n    path: first\n  - id: second\n    path: second\n  - id: alias\n    path: first\n");
        repo
    }

    fn write(&self, path: &str, content: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }

    fn config(&self) -> Config {
        Config::load(&self.0).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn task(id: &str, assignees: &str, archive: &str) -> String {
    format!(
        "---\ntype: task\nid: {id}\n{assignees}\ncustom: [yes, no] # retain\ntask_status: todo\ntitle: Sample\ncreated: 2026-01-01\n{archive}---\n\nKeep this body  "
    )
}

#[test]
fn validates_forge_usernames_and_preserves_registry_and_task_bytes() {
    let repo = Repo::new();
    let registry =
        "# Registry\r\nusers:\r\n  - id: '@jo'\r\n    kind: human\r\n    role: owner # keep\r\n";
    let task = task("TL-1", "assignees: ['@jo']", "");
    repo.write(USERS, registry);
    repo.write(FIRST, &task);
    let github = "a".repeat(39);
    let gitlab = format!("jo.ng_{}", "z".repeat(249));
    update_user(
        &repo.0,
        "@jo",
        &UserPatch {
            github: Some(Some(github.clone())),
            gitlab: Some(Some(gitlab.clone())),
            ..Default::default()
        },
    )
    .unwrap();
    let updated = format!("{registry}    github: {github}\r\n    gitlab: {gitlab}\r\n");
    assert_eq!(repo.read(USERS), updated);
    let users = list_users(&repo.0).unwrap();
    assert_eq!(users[0].user.github.as_deref(), Some(github.as_str()));
    assert_eq!(users[0].user.gitlab.as_deref(), Some(gitlab.as_str()));
    for bad in [
        "-jo",
        "jo-",
        "jo--ng",
        "jo_ng",
        "jo.ng",
        "jô",
        "jo/ng",
        &"a".repeat(40),
    ] {
        let patch = UserPatch {
            github: Some(Some(bad.into())),
            ..Default::default()
        };
        assert!(
            matches!(
                update_user(&repo.0, "@jo", &patch),
                Err(WriteError::Invalid(_))
            ),
            "{bad}"
        );
    }
    for bad in [
        "j",
        ".jo",
        "jo.",
        "jo.git",
        "jo.atom",
        "jo.png",
        "jo/ng",
        "jô",
        &"a".repeat(256),
    ] {
        let patch = UserPatch {
            gitlab: Some(Some(bad.into())),
            ..Default::default()
        };
        assert!(
            matches!(
                update_user(&repo.0, "@jo", &patch),
                Err(WriteError::Invalid(_))
            ),
            "{bad}"
        );
    }
    assert_eq!(repo.read(USERS), updated);
    update_user(
        &repo.0,
        "@jo",
        &UserPatch {
            github: Some(None),
            gitlab: Some(None),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(repo.read(USERS), registry);
    assert_eq!(repo.read(FIRST), task);
    repo.write(USERS, &format!("{registry}    github: [invalid]\r\n"));
    assert!(list_users(&repo.0).is_err());
}

#[test]
fn adds_and_updates_users_without_touching_other_yaml() {
    let repo = Repo::new();
    let user = NewUser {
        email: None,
        id: "@sam".into(),
        name: Some("Sam".into()),
        kind: UserKind::Human,
        github: None,
        gitlab: None,
    };
    add_user(&repo.0, &user).unwrap();
    assert_eq!(
        repo.read(USERS),
        "users:\n  - id: \"@sam\"\n    name: Sam\n    kind: human\n"
    );
    assert!(matches!(
        add_user(&repo.0, &user),
        Err(WriteError::Invalid(_))
    ));
    assert!(matches!(
        add_user(
            &repo.0,
            &NewUser {
                email: None,
                id: "sam".into(),
                ..user
            }
        ),
        Err(WriteError::Invalid(_))
    ));
    let registry = "# Registry\nusers: # managed\n  - role: owner # keep\n    id: '@sam'\n    kind: human # kind\n    extra: {team: west}\n  # keep next user nearby\n  - id: \"@lia\"\n    name: Lia\n    kind: human\ncustom: true\n".replace('\n', "\r\n");
    repo.write(USERS, &registry);
    let change = UserPatch {
        email: Some(Some("sam@example.invalid".into())),
        name: Some(Some("Sam: West".into())),
        kind: Some(UserKind::Agent),
        ..Default::default()
    };
    update_user(&repo.0, "@sam", &change).unwrap();
    let edited = registry
        .replace("kind: human # kind", "kind: agent # kind")
        .replace(
            "    extra: {team: west}",
            "    extra: {team: west}\r\n    name: \"Sam: West\"",
        );
    let edited = edited.replace(
        "    name: \"Sam: West\"",
        "    name: \"Sam: West\"\r\n    email: \"sam@example.invalid\"",
    );
    assert_eq!(repo.read(USERS), edited);
    let duplicate = UserPatch {
        email: Some(Some("SAM@example.invalid".into())),
        ..Default::default()
    };
    assert!(matches!(
        update_user(&repo.0, "@lia", &duplicate),
        Err(WriteError::Invalid(_))
    ));
    assert_eq!(repo.read(USERS), edited);
    update_user(
        &repo.0,
        "@sam",
        &UserPatch {
            email: Some(None),
            name: Some(None),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        repo.read(USERS),
        edited.replace(
            "    name: \"Sam: West\"\r\n    email: \"sam@example.invalid\"\r\n",
            ""
        )
    );
    let user = NewUser {
        email: None,
        id: "@new".into(),
        name: None,
        kind: UserKind::Agent,
        github: None,
        gitlab: None,
    };
    add_user(&repo.0, &user).unwrap();
    let appended = edited
        .replace(
            "    name: \"Sam: West\"\r\n    email: \"sam@example.invalid\"\r\n",
            "",
        )
        .replace(
            "custom: true",
            "  - id: \"@new\"\r\n    kind: agent\r\ncustom: true",
        );
    assert_eq!(repo.read(USERS), appended);
    assert!(repo.config().remove_user(&repo.0, "@sam", false).is_err());
    assert_eq!(repo.read(USERS), appended);
    repo.write(USERS, "users: [{id: '@sam', kind: human, role: owner}]");
    assert!(update_user(&repo.0, "@sam", &change).is_err());
    assert_eq!(
        repo.read(USERS),
        "users: [{id: '@sam', kind: human, role: owner}]"
    );
}

#[test]
fn renames_and_removes_assignments_including_archived_with_rollback() {
    let repo = Repo::new();
    let registry = "users:\n  - id: \"@sam\"\n    kind: human\n    role: owner\n  - id: \"@lia\"\n    kind: agent\nother: true\n";
    let block =
        task("TL-1", "assignees: # keep\n  - \"@sam\"\n  - \"@lia\"", "").replace('\n', "\r\n");
    let flow = task("TL-2", "assignees: [\"@sam\"] # keep", "archived: true\n");
    repo.write(USERS, registry);
    repo.write(FIRST, &block);
    repo.write(SECOND, &flow);
    // An unrelated invalid task has no assignees and stays untouched.
    let invalid =
        task("TL-3", "assignees: []", "").replace("task_status: todo", "task_status: unknown");
    repo.write("second/TL-3.md", &invalid);
    let config = repo.config();
    assert_eq!(
        list_users(&repo.0)
            .unwrap()
            .iter()
            .map(|u| u.task_count)
            .collect::<Vec<_>>(),
        [2, 1]
    );
    assert!(matches!(
        config.remove_user(&repo.0, "@sam", false),
        Err(WriteError::Refused(_))
    ));
    assert!(matches!(
        config.rename_user(&repo.0, "@sam", "@lia"),
        Err(WriteError::Invalid(_))
    ));
    let blocked = ".tasklode/users.tasklode-tmp";
    repo.write(blocked, "simulate a failed final write");
    assert!(config.rename_user(&repo.0, "@sam", "@sid").is_err());
    assert_eq!(repo.read(USERS), registry);
    assert_eq!(repo.read(FIRST), block);
    assert_eq!(repo.read(SECOND), flow);
    fs::remove_file(repo.0.join(blocked)).unwrap();
    config.rename_user(&repo.0, "@sam", "@sid").unwrap();
    assert_eq!(repo.read(USERS), registry.replace("@sam", "@sid"));
    assert_eq!(repo.read(FIRST), block.replace("@sam", "@sid"));
    assert_eq!(repo.read(SECOND), flow.replace("@sam", "@sid"));
    config.remove_user(&repo.0, "@sid", true).unwrap();
    assert_eq!(
        repo.read(USERS),
        "users:\n  - id: \"@lia\"\n    kind: agent\nother: true\n"
    );
    assert_eq!(repo.read(FIRST), block.replace("  - \"@sam\"\r\n", ""));
    assert_eq!(repo.read(SECOND), flow.replace("[\"@sam\"]", "[]"));
    assert_eq!(repo.read("second/TL-3.md"), invalid);
    config.remove_user(&repo.0, "@lia", true).unwrap();
    assert_eq!(repo.read(USERS), "users: []\nother: true\n");
    assert_eq!(
        repo.read(FIRST),
        block.replace(
            "assignees: # keep\r\n  - \"@sam\"\r\n  - \"@lia\"",
            "assignees: [] # keep"
        )
    );
}

#[test]
fn refuses_a_rename_that_would_drop_task_comments_or_edit_an_invalid_assignee() {
    let repo = Repo::new();
    let registry = "users:\n  - id: \"@sam\"\n    kind: human\n";
    repo.write(USERS, registry);
    for text in [
        task("TL-1", "assignees:\n  - \"@sam\" # protect", ""),
        task("TL-1", "assignees: [\"@sam\"]", "")
            .replace("task_status: todo", "task_status: unknown"),
    ] {
        repo.write(FIRST, &text);
        assert!(repo.config().rename_user(&repo.0, "@sam", "@sid").is_err());
        assert_eq!(repo.read(USERS), registry);
        assert_eq!(repo.read(FIRST), text);
    }
}

#[test]
fn renaming_a_user_moves_exact_preferences_and_refuses_to_clobber_another_file() {
    let repo = Repo::new();
    let registry = "users:\n  - id: '@sam'\n    kind: human\n";
    let task = task("TL-1", "assignees: ['@sam']", "");
    let prefs = "# view\r\nmode: dark\r\ncustom: yes\r\n";
    repo.write(USERS, registry);
    repo.write(FIRST, &task);
    repo.write(".tasklode/preferences/sam.yml", prefs);
    repo.write(".tasklode/preferences/renamed.yml", "theme: tasklode\n");

    let config = repo.config();
    assert!(matches!(
        config.rename_user(&repo.0, "@sam", "@renamed"),
        Err(WriteError::Conflict(_))
    ));
    assert_eq!(repo.read(USERS), registry);
    assert_eq!(repo.read(FIRST), task);
    assert_eq!(repo.read(".tasklode/preferences/sam.yml"), prefs);
    assert_eq!(
        repo.read(".tasklode/preferences/renamed.yml"),
        "theme: tasklode\n"
    );

    config.rename_user(&repo.0, "@sam", "@next").unwrap();
    assert!(!repo.0.join(".tasklode/preferences/sam.yml").exists());
    assert_eq!(repo.read(".tasklode/preferences/next.yml"), prefs);
}

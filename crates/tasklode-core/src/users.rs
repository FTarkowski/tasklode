//! Format-preserving changes to the people registry and task assignments.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use saphyr::{Scalar, Yaml};
use serde::{Deserialize, Serialize};

use crate::board::{duplicate_ids, duplicate_problem, parse_users, validate_assignee};
use crate::edit::{self, Edit};
use crate::settings::{
    present, quote, read_settings, replace_setting, settings_error, write_changes_then,
    write_settings_file,
};
use crate::tasks::apply_list;
use crate::{Card, Config, Invalid, ParseError, TaskFile, User, WriteError};

const USERS: &str = ".tasklode/users.yml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserKind {
    Human,
    Agent,
}

impl UserKind {
    fn text(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Agent => "agent",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewUser {
    pub id: String,
    pub name: Option<String>,
    pub email: Option<String>,
    pub kind: UserKind,
    pub github: Option<String>,
    pub gitlab: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserPatch {
    #[serde(default, deserialize_with = "present")]
    pub name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub email: Option<Option<String>>,
    pub kind: Option<UserKind>,
    #[serde(default, deserialize_with = "present")]
    pub github: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub gitlab: Option<Option<String>>,
}

pub const EMAIL_PRIVACY: &str = "Emails in users.yml are visible to everyone who can read the repository. Use a GitHub or GitLab noreply address to keep your personal email private.";

#[derive(Debug, Serialize)]
pub struct UserImportCandidate {
    #[serde(flatten)]
    pub user: User,
    pub noreply: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserImportSelection {
    pub id: String,
    pub name: Option<String>,
    pub email: Option<String>,
    pub keep_email: bool,
}

#[derive(Debug, Serialize)]
pub struct UserUsage {
    #[serde(flatten)]
    pub user: User,
    pub task_count: usize,
}

pub fn list_users(root: &Path) -> Result<Vec<UserUsage>, WriteError> {
    let (_, users) = read_users(root)?;
    let config = Config::load(root).map_err(WriteError::File)?;
    let mut counts = HashMap::new();
    let mut seen = HashSet::new();
    for card in config
        .boards
        .iter()
        .flat_map(|board| config.read_board(root, board).0)
    {
        let path = root.join(card.path);
        if seen.insert(fs::canonicalize(&path).unwrap_or(path)) {
            for id in card.assignees.into_iter().collect::<HashSet<_>>() {
                *counts.entry(id).or_insert(0) += 1;
            }
        }
    }
    Ok(users
        .into_iter()
        .map(|user| UserUsage {
            task_count: counts.get(&user.id).copied().unwrap_or(0),
            user,
        })
        .collect())
}

pub fn add_user(root: &Path, user: &NewUser) -> Result<(), WriteError> {
    let (text, users) = read_users(root)?;
    let member = validated_new_user(&users, user)?;
    append_users(root, text.as_deref(), users, vec![member])
}

fn validated_new_user(users: &[User], user: &NewUser) -> Result<User, WriteError> {
    valid_id(&user.id)?;
    let name = user.name.as_deref().map(valid_name).transpose()?;
    let email = user.email.as_deref().map(valid_email).transpose()?;
    let github = user
        .github
        .as_deref()
        .map(|name| valid_username("github", name))
        .transpose()?;
    let gitlab = user
        .gitlab
        .as_deref()
        .map(|name| valid_username("gitlab", name))
        .transpose()?;
    available_email(users, email)?;
    available(users, &user.id)?;
    Ok(User {
        id: user.id.clone(),
        name: name.map(str::to_owned),
        email: email.map(str::to_owned),
        kind: user.kind.text().into(),
        github: github.map(str::to_owned),
        gitlab: gitlab.map(str::to_owned),
    })
}

fn append_users(
    root: &Path,
    text: Option<&str>,
    users: Vec<User>,
    added: Vec<User>,
) -> Result<(), WriteError> {
    if added.is_empty() {
        return Ok(());
    }
    let path = root.join(USERS);
    let updated = render_added_users(&path, text, users, added)?;
    write_settings_file(&path, text, &updated)
}

pub(crate) fn plan_new_users(
    root: &Path,
    selected: &[NewUser],
) -> Result<(Option<String>, String), WriteError> {
    let (text, mut users) = read_users(root)?;
    let count = users.len();
    for user in selected {
        users.push(validated_new_user(&users, user)?);
    }
    let added = users.split_off(count);
    let updated = render_added_users(&root.join(USERS), text.as_deref(), users, added)?;
    Ok((text, updated))
}

fn render_added_users(
    path: &Path,
    text: Option<&str>,
    mut users: Vec<User>,
    added: Vec<User>,
) -> Result<String, WriteError> {
    let entries: Vec<_> = added
        .iter()
        .map(|user| {
            let mut entry = format!("id: {}\n", quote(&user.id));
            for (key, value) in [
                ("name", &user.name),
                ("email", &user.email),
                ("github", &user.github),
                ("gitlab", &user.gitlab),
            ] {
                if let Some(value) = value {
                    entry.push_str(&format!("{key}: {}\n", quote(value)));
                }
            }
            entry.push_str(&format!("kind: {}\n", user.kind));
            entry
        })
        .collect();
    let updated = edit_users(
        path,
        text.unwrap_or(""),
        users.len(),
        None,
        UserEdit::Add(&entries),
    )?;
    users.extend(added);
    check_users(path, &updated, &users)?;
    Ok(updated)
}

pub fn plan_user_import(root: &Path) -> Result<Vec<UserImportCandidate>, WriteError> {
    let (_, users) = read_users(root)?;
    git_authors(root, &users)
}

pub fn import_users(
    root: &Path,
    selected: Vec<UserImportSelection>,
) -> Result<Vec<String>, WriteError> {
    if selected.is_empty() {
        return Ok(Vec::new());
    }
    let (text, users) = read_users(root)?;
    let plan = git_authors(root, &users)?;
    let mut candidates: HashMap<_, _> = plan
        .into_iter()
        .map(|entry| (entry.user.id.clone(), entry.user))
        .collect();
    let mut added = Vec::new();
    for selection in selected {
        let mut user = candidates
            .remove(&selection.id)
            .filter(|user| user.name == selection.name && user.email == selection.email)
            .ok_or_else(|| {
                WriteError::Refused(
                    "Git authors or members changed. Review the import plan again.".into(),
                )
            })?;
        if !selection.keep_email {
            user.email = None;
        }
        added.push(user);
    }
    let ids = added.iter().map(|user| user.id.clone()).collect();
    append_users(root, text.as_deref(), users, added)?;
    Ok(ids)
}

fn git_authors(root: &Path, users: &[User]) -> Result<Vec<UserImportCandidate>, WriteError> {
    let mut git = Command::new("git");
    git.current_dir(root).env("GIT_NO_LAZY_FETCH", "1");
    let output = git
        .args(["shortlog", "-sne", "HEAD", "--"])
        .output()
        .map_err(|error| WriteError::File(format!("git shortlog: {error}")))?;
    if !output.status.success() {
        let head = Command::new("git")
            .current_dir(root)
            .args(["rev-parse", "--verify", "--quiet", "HEAD"])
            .output();
        if head.is_ok_and(|head| head.status.code() == Some(1)) {
            return Ok(Vec::new());
        }
        return Err(WriteError::File(
            "could not read local Git history (git shortlog failed)".into(),
        ));
    }
    let mut emails: HashSet<_> = users
        .iter()
        .filter_map(|user| user.email.as_ref())
        .map(|email| email.to_ascii_lowercase())
        .collect();
    let mut ids: HashSet<_> = users.iter().map(|user| user.id.clone()).collect();
    let mut without_email = HashSet::new();
    let mut plan = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Some((_, author)) = line.split_once('\t') else {
            continue;
        };
        let Some((name, email)) = author
            .strip_suffix('>')
            .and_then(|author| author.rsplit_once(" <"))
        else {
            continue;
        };
        let email = valid_email(email).ok();
        if !match email {
            Some(email) => emails.insert(email.to_ascii_lowercase()),
            None => without_email.insert(author.to_owned()),
        } {
            continue;
        }
        let stem = crate::tasks::slug(name, "member");
        let base = format!("@{stem}");
        let mut id = base.clone();
        for suffix in 2.. {
            if ids.insert(id.clone()) {
                break;
            }
            id = format!("{base}-{suffix}");
        }
        let name: String = name
            .chars()
            .map(|c| if invalid_name_char(c) { ' ' } else { c })
            .take(60)
            .collect();
        let address = email.and_then(|email| email.split_once('@'));
        let github = address
            .filter(|(_, domain)| domain.eq_ignore_ascii_case("users.noreply.github.com"))
            .and_then(|(local, _)| {
                let login = match local.split_once('+') {
                    Some((id, login))
                        if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) =>
                    {
                        login
                    }
                    _ => local,
                };
                valid_username("github", login).ok().map(str::to_owned)
            });
        let noreply = address.is_some_and(|(_, domain)| {
            ["users.noreply.github.com", "users.noreply.gitlab.com"]
                .iter()
                .any(|host| domain.eq_ignore_ascii_case(host))
        });
        plan.push(UserImportCandidate {
            user: User {
                id,
                name: valid_name(&name).ok().map(str::to_owned),
                email: email.map(str::to_owned),
                kind: UserKind::Human.text().into(),
                github,
                gitlab: None,
            },
            noreply,
        });
    }
    Ok(plan)
}

pub fn update_user(root: &Path, id: &str, patch: &UserPatch) -> Result<(), WriteError> {
    let (text, mut users) = read_users(root)?;
    let index = find(&users, id)?;
    let name = validated_patch(&patch.name, valid_name)?;
    let email = validated_patch(&patch.email, valid_email)?;
    if let Some(email) = email {
        available_email(users.iter().filter(|user| user.id != id), email)?;
    }
    let github = validated_patch(&patch.github, |name| valid_username("github", name))?;
    let gitlab = validated_patch(&patch.gitlab, |name| valid_username("gitlab", name))?;
    let changes = [
        ("name", name),
        ("email", email),
        ("github", github),
        ("gitlab", gitlab),
    ];
    let rendered = changes.map(|(_, value)| value.flatten().map(quote));
    let user = &mut users[index];
    let mut edits = Vec::new();
    let fields = [
        &mut user.name,
        &mut user.email,
        &mut user.github,
        &mut user.gitlab,
    ];
    for (((key, value), rendered), field) in changes.into_iter().zip(&rendered).zip(fields) {
        if let Some(value) = value {
            *field = value.map(str::to_owned);
            edits.push(match rendered.as_deref() {
                Some(value) => Edit::Set { key, value },
                None => Edit::Remove { key },
            });
        }
    }
    if let Some(kind) = patch.kind {
        users[index].kind = kind.text().into();
        edits.push(Edit::Set {
            key: "kind",
            value: kind.text(),
        });
    }
    if edits.is_empty() {
        return Ok(());
    }
    let path = root.join(USERS);
    let text = text.expect("a user implies a users file");
    let updated = edit_users(
        &path,
        &text,
        users.len(),
        Some(index),
        UserEdit::Patch(&edits),
    )?;
    check_users(&path, &updated, &users)?;
    if updated != text {
        write_settings_file(&path, Some(&text), &updated)?;
    }
    Ok(())
}

fn validated_patch<'a>(
    value: &'a Option<Option<String>>,
    validate: impl FnOnce(&'a str) -> Result<&'a str, WriteError>,
) -> Result<Option<Option<&'a str>>, WriteError> {
    value
        .as_ref()
        .map(|value| value.as_deref().map(validate).transpose())
        .transpose()
}

impl Config {
    pub fn rename_user(&self, root: &Path, id: &str, replacement: &str) -> Result<(), WriteError> {
        valid_id(replacement)?;
        self.change_user(root, id, Some(replacement), true)
    }

    pub fn remove_user(&self, root: &Path, id: &str, clear: bool) -> Result<(), WriteError> {
        self.change_user(root, id, None, clear)
    }

    fn change_user(
        &self,
        root: &Path,
        id: &str,
        replacement: Option<&str>,
        clear: bool,
    ) -> Result<(), WriteError> {
        let (text, mut users) = read_users(root)?;
        let index = find(&users, id)?;
        if replacement == Some(id) {
            return Ok(());
        }

        let path = root.join(USERS);
        let text = text.expect("a user implies a users file");
        let count = users.len();
        let updated = if let Some(next) = replacement {
            available(&users, next)?;
            users[index].id = next.into();
            let edit = Edit::Set {
                key: "id",
                value: &quote(next),
            };
            edit_users(&path, &text, count, Some(index), UserEdit::Patch(&[edit]))?
        } else {
            users.remove(index);
            edit_users(&path, &text, count, Some(index), UserEdit::Remove)?
        };
        check_users(&path, &updated, &users)?;

        let assigned = referencing_tasks(
            root,
            self,
            self.boards.iter(),
            &self.fields.assignees,
            true,
            id,
            |card| card.assignees.iter().any(|assignee| assignee == id),
        )?;
        if !clear && !assigned.is_empty() {
            return Err(WriteError::Refused(format!(
                "{} task(s) still use `{id}` (archived ones included); request clear to remove assignments",
                assigned.len()
            )));
        }
        let mut changes = Vec::new();
        for (task_path, card) in assigned {
            let original = read_settings(&task_path)?;
            let mut file =
                TaskFile::parse(&original).map_err(|e| settings_error(&task_path, &e))?;
            let current = self
                .card_from_file(card.path, &file)
                .map_err(|_| WriteError::Conflict(task_path.clone()))?;
            if current.id != card.id || current.assignees != card.assignees {
                return Err(WriteError::Conflict(task_path));
            }
            let assignees: Vec<&str> = current
                .assignees
                .iter()
                .filter_map(|assignee| {
                    if assignee == id {
                        replacement
                    } else {
                        Some(assignee.as_str())
                    }
                })
                .collect();
            apply_list(&mut file, &self.fields.assignees, &assignees)
                .map_err(|e| settings_error(&task_path, &e))?;
            if let Some(actor) = self.actor.as_deref() {
                let actor = if actor == id {
                    replacement.unwrap_or(actor)
                } else {
                    actor
                };
                crate::tasks::stamp_update(&mut file, &crate::tasks::now(), Some(actor))
                    .map_err(|e| settings_error(&task_path, &e))?;
            }
            changes.push((task_path, original, file.to_text()));
        }
        changes.push((path, text, updated));
        write_changes_then(&changes, || {
            if let Some(replacement) = replacement
                && valid_id(id).is_ok()
            {
                crate::preferences::move_file(root, id, replacement)?;
            }
            Ok(())
        })
    }
}

pub(crate) fn referencing_tasks<'a>(
    root: &Path,
    config: &Config,
    boards: impl Iterator<Item = &'a crate::BoardDef>,
    field: &str,
    list: bool,
    id: &str,
    matches: impl Fn(&Card) -> bool,
) -> Result<Vec<(PathBuf, Card)>, WriteError> {
    let mut cards = Vec::new();
    for board in boards {
        let (found, invalid) = config.read_board(root, board);
        for problem in invalid {
            if invalid_may_use(root, &problem, field, list, id) {
                return Err(WriteError::Refused(format!(
                    "{}: {}",
                    problem.path, problem.error
                )));
            }
        }
        cards.extend(found);
    }
    let duplicates = duplicate_ids(root, cards.iter());
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for card in cards.into_iter().filter(matches) {
        if let Some(problem) = duplicate_problem(&card, &duplicates) {
            return Err(WriteError::Refused(format!(
                "{}: {}",
                problem.path, problem.error
            )));
        }
        let path = root.join(&card.path);
        let path = fs::canonicalize(&path).map_err(|e| settings_error(&path, &e))?;
        if seen.insert(path.clone()) {
            result.push((path, card));
        }
    }
    Ok(result)
}

fn invalid_may_use(root: &Path, problem: &Invalid, field: &str, list: bool, id: &str) -> bool {
    let Ok(text) = fs::read_to_string(root.join(&problem.path)) else {
        return true;
    };
    let file = match TaskFile::parse(&text) {
        Ok(file) => file,
        Err(ParseError::MissingFrontmatter) => return false,
        Err(ParseError::UnclosedFrontmatter) => return true,
    };
    let Ok(mapping) = edit::read_mapping(file.frontmatter()) else {
        return true;
    };
    let key = Yaml::Value(Scalar::String(field.into()));
    mapping.get(&key).is_some_and(|value| {
        if !list {
            return value.as_str().is_none_or(|priority| priority == id);
        }
        value.as_vec().is_none_or(|items| {
            items
                .iter()
                .any(|item| item.as_str().is_none_or(|assignee| assignee == id))
        })
    })
}

fn read_users(root: &Path) -> Result<(Option<String>, Vec<User>), WriteError> {
    let path = root.join(USERS);
    match fs::read_to_string(&path) {
        Ok(text) => {
            let users = parse_users(&text).map_err(|e| settings_error(&path, &e))?;
            Ok((Some(text), users))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((None, Vec::new())),
        Err(e) => Err(settings_error(&path, &e)),
    }
}

fn check_users(path: &Path, text: &str, expected: &[User]) -> Result<(), WriteError> {
    let actual = parse_users(text).map_err(|e| settings_error(path, &e))?;
    if actual != expected {
        return Err(settings_error(
            path,
            &"edit changed the users list unexpectedly",
        ));
    }
    Ok(())
}

fn find(users: &[User], id: &str) -> Result<usize, WriteError> {
    users
        .iter()
        .position(|user| user.id == id)
        .ok_or_else(|| WriteError::NotFound(format!("no user `{id}`")))
}

fn available(users: &[User], id: &str) -> Result<(), WriteError> {
    if validate_assignee(users, id).is_ok() {
        return Err(WriteError::Invalid(format!("user `{id}` already exists")));
    }
    Ok(())
}

pub(crate) fn valid_id(id: &str) -> Result<(), WriteError> {
    let name = id.strip_prefix('@').unwrap_or("");
    if name.is_empty()
        || name.len() > 60
        || !name.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(WriteError::Invalid(
            "user ID must start with @ and use letters, digits, -, _ or .".into(),
        ));
    }
    Ok(())
}

fn valid_email(email: &str) -> Result<&str, WriteError> {
    let email = email.trim();
    if email.len() <= 254
        && !email.contains(|c: char| c.is_whitespace() || c.is_control())
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && !domain.is_empty() && !domain.contains('@')
        })
    {
        Ok(email)
    } else {
        Err(WriteError::Invalid(
            "email must be an address such as name@example.org".into(),
        ))
    }
}

fn available_email<'a>(
    users: impl IntoIterator<Item = &'a User>,
    email: Option<&str>,
) -> Result<(), WriteError> {
    if let Some(email) = email
        && users.into_iter().any(|user| {
            user.email
                .as_deref()
                .is_some_and(|value| value.eq_ignore_ascii_case(email))
        })
    {
        return Err(WriteError::Invalid(
            "email is already assigned to another member".into(),
        ));
    }
    Ok(())
}

fn valid_name(name: &str) -> Result<&str, WriteError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(invalid_name_char) {
        return Err(WriteError::Invalid(
            "name must be one line of 1 to 60 characters".into(),
        ));
    }
    Ok(name)
}

fn invalid_name_char(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

pub(crate) fn valid_username<'a>(forge: &str, name: &'a str) -> Result<&'a str, WriteError> {
    let alphanumeric = |c: char| c.is_ascii_alphanumeric();
    let valid = match forge {
        "github" => {
            name.len() <= 39
                && name.starts_with(alphanumeric)
                && name.ends_with(alphanumeric)
                && !name.contains("--")
                && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        }
        // shortcut: validate the public username format locally; defer reserved names
        // and the full MIME extension list to GitLab until account lookup is needed.
        "gitlab" => {
            (2..=255).contains(&name.len())
                && name.starts_with(alphanumeric)
                && !name.ends_with('.')
                && ![".git", ".atom", ".png"]
                    .iter()
                    .any(|suffix| name.to_ascii_lowercase().ends_with(suffix))
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
        }
        _ => unreachable!("unknown forge"),
    };
    if valid {
        Ok(name)
    } else {
        Err(WriteError::Invalid(format!("invalid {forge} username")))
    }
}

#[derive(Clone, Copy)]
enum UserEdit<'a> {
    Add(&'a [String]),
    Patch(&'a [Edit<'a>]),
    Remove,
}

// shortcut: edit block lists of compact mappings; extend span detection when
// flow-style user registries or expanded mappings need editing.
fn edit_users(
    path: &Path,
    text: &str,
    count: usize,
    index: Option<usize>,
    action: UserEdit<'_>,
) -> Result<String, WriteError> {
    let unsupported = || {
        settings_error(
            path,
            &"expected a block list of user mappings; use `users: []` for an empty list",
        )
    };
    let indent_entry = |entry: &str, indent: usize| {
        let prefix = " ".repeat(indent);
        entry
            .split_inclusive('\n')
            .enumerate()
            .map(|(line, value)| format!("{prefix}{}{value}", if line == 0 { "- " } else { "  " }))
            .collect::<String>()
    };
    if count == 0
        && let UserEdit::Add(entries) = action
    {
        let list: String = entries.iter().map(|entry| indent_entry(entry, 2)).collect();
        return replace_setting(
            path,
            text,
            "users",
            &format!("\n{}", list.trim_end_matches('\n')),
        );
    }

    let (indent, body, entries) =
        edit::block_list_entries(text, "users").ok_or_else(unsupported)?;
    if entries.len() != count {
        return Err(unsupported());
    }
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut list = text[body.clone()].to_owned();
    let mut patched = None;
    match action {
        UserEdit::Add(entries) => {
            if !list.ends_with('\n') {
                list.push_str(eol);
            }
            for entry in entries {
                list.push_str(&indent_entry(entry, indent).replace('\n', eol));
            }
        }
        UserEdit::Patch(edits) => {
            let span = entries[index.expect("patch index")].clone();
            let entry = &text[span.clone()];
            let prefix = " ".repeat(indent + 2);
            let mut lines = entry.split_inclusive('\n');
            let mut mapping = lines
                .next()
                .and_then(|line| line.get(indent..)?.strip_prefix("- "))
                .ok_or_else(unsupported)?
                .to_owned();
            for line in lines {
                if let Some(line) = line.strip_prefix(&prefix) {
                    mapping.push_str(line);
                } else {
                    return Err(unsupported());
                }
            }
            // The mapping must mean the same thing on its own. For example,
            // a value aliased from another user cannot be safely edited here.
            let (_, original) = registry(path, text)?;
            let before = edit::read_mapping(&mapping).map_err(|e| settings_error(path, &e))?;
            if !matches!(&original[index.expect("patch index")], Yaml::Mapping(value) if *value == before)
            {
                return Err(unsupported());
            }
            drop(before);
            for edit in edits {
                if !mapping.ends_with('\n') {
                    mapping.push_str(eol);
                }
                mapping =
                    edit::apply(&mapping, *edit, eol).map_err(|e| settings_error(path, &e))?;
            }
            // Removing the first key can leave its comment before the mapping.
            // YAML allows that, but it no longer fits the compact list entry.
            if mapping
                .lines()
                .next()
                .is_none_or(|line| line.trim_start().starts_with('#') || line.trim().is_empty())
            {
                return Err(unsupported());
            }
            list.replace_range(
                span.start - body.start..span.end - body.start,
                &indent_entry(&mapping, indent),
            );
            patched = Some(mapping);
        }
        UserEdit::Remove => {
            let span = entries[index.expect("remove index")].clone();
            if edit::has_protected_trivia(&text[span.clone()]) {
                return Err(settings_error(
                    path,
                    &"removing this user would delete a comment or blank line",
                ));
            }
            list.replace_range(span.start - body.start..span.end - body.start, "");
        }
    }
    let updated = if list.is_empty() {
        replace_setting(path, text, "users", "[]")?
    } else {
        let mut updated = text.to_owned();
        updated.replace_range(body, &list);
        updated
    };

    let (original, mut previous) = registry(path, text)?;
    let (current, actual) = registry(path, &updated)?;
    if let Some(index) = index {
        previous.remove(index);
    }
    let mut actual = actual;
    let (start, expected) = match &action {
        UserEdit::Add(entries) => (count, *entries),
        UserEdit::Patch(_) => (index.expect("patch index"), patched.as_slice()),
        UserEdit::Remove => (0, &[][..]),
    };
    for (offset, entry) in expected.iter().enumerate() {
        let expected = edit::read_mapping(entry).map_err(|e| settings_error(path, &e))?;
        if !matches!(actual.get(start + offset), Some(Yaml::Mapping(value)) if *value == expected) {
            return Err(unsupported());
        }
    }
    actual.drain(start..start + expected.len());
    if original != current || previous != actual {
        return Err(settings_error(
            path,
            &"edit changed other users or settings unexpectedly",
        ));
    }
    drop((current, actual));
    Ok(updated)
}

fn registry<'a>(
    path: &Path,
    text: &'a str,
) -> Result<(saphyr::Mapping<'a>, Vec<Yaml<'a>>), WriteError> {
    let mut mapping = edit::read_mapping(text).map_err(|e| settings_error(path, &e))?;
    let key = Yaml::Value(Scalar::String("users".into()));
    let Some(Yaml::Sequence(users)) = mapping.remove(&key) else {
        return Err(settings_error(path, &"expected a users list"));
    };
    Ok((mapping, users))
}

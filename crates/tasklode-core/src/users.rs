//! Format-preserving changes to the people registry and task assignments.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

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
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserPatch {
    #[serde(default, deserialize_with = "present")]
    pub name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub email: Option<Option<String>>,
    pub kind: Option<UserKind>,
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
    valid_id(&user.id)?;
    let name = user.name.as_deref().map(valid_name).transpose()?;
    let email = user.email.as_deref().map(valid_email).transpose()?;
    let (text, mut users) = read_users(root)?;
    available_email(&users, email)?;
    available(&users, &user.id)?;
    let name_line = name
        .map(|value| format!("name: {}\n", quote(value)))
        .unwrap_or_default();
    let email_line = email
        .map(|value| format!("email: {}\n", quote(value)))
        .unwrap_or_default();
    let entry = format!(
        "id: {}\n{name_line}{email_line}kind: {}\n",
        quote(&user.id),
        user.kind.text()
    );
    users.push(User {
        id: user.id.clone(),
        name: name.map(str::to_owned),
        email: email.map(str::to_owned),
        kind: user.kind.text().into(),
    });
    let path = root.join(USERS);
    let before = text.as_deref().unwrap_or("");
    let updated = edit_users(&path, before, users.len() - 1, None, UserEdit::Add(&entry))?;
    check_users(&path, &updated, &users)?;
    write_settings_file(&path, text.as_deref(), &updated)
}

pub fn update_user(root: &Path, id: &str, patch: &UserPatch) -> Result<(), WriteError> {
    let (text, mut users) = read_users(root)?;
    let index = find(&users, id)?;
    let name = patch
        .name
        .as_ref()
        .map(|value| value.as_deref().map(valid_name).transpose())
        .transpose()?;
    let email = patch
        .email
        .as_ref()
        .map(|value| value.as_deref().map(valid_email).transpose())
        .transpose()?;
    if let Some(email) = email {
        available_email(users.iter().filter(|user| user.id != id), email)?;
    }
    let rendered_name = name.flatten().map(quote);
    let rendered_email = email.flatten().map(quote);
    let user = &mut users[index];
    let mut edits = Vec::new();
    for (key, value, rendered, field) in [
        ("name", name, rendered_name.as_deref(), &mut user.name),
        ("email", email, rendered_email.as_deref(), &mut user.email),
    ] {
        if let Some(value) = value {
            *field = value.map(str::to_owned);
            edits.push(match rendered {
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

        let assigned = referencing_tasks(root, self, &self.fields.assignees, true, id, |card| {
            card.assignees.iter().any(|assignee| assignee == id)
        })?;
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
            let (current, _) = self
                .card_with_created(card.path, &file)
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

pub(crate) fn referencing_tasks(
    root: &Path,
    config: &Config,
    field: &str,
    list: bool,
    id: &str,
    matches: impl Fn(&Card) -> bool,
) -> Result<Vec<(PathBuf, Card)>, WriteError> {
    let mut cards = Vec::new();
    for board in &config.boards {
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
    if name.is_empty()
        || name.chars().count() > 60
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err(WriteError::Invalid(
            "name must be one line of 1 to 60 characters".into(),
        ));
    }
    Ok(name)
}

enum UserEdit<'a> {
    Add(&'a str),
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
        && let UserEdit::Add(entry) = action
    {
        return replace_setting(
            path,
            text,
            "users",
            &format!("\n{}", indent_entry(entry, 2).trim_end_matches('\n')),
        );
    }

    let (indent, body, entries) =
        edit::block_list_entries(text, "users").ok_or_else(unsupported)?;
    if entries.len() != count {
        return Err(unsupported());
    }
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut list = text[body.clone()].to_owned();
    let mut expected_entry = None;
    let added = matches!(action, UserEdit::Add(_));
    match action {
        UserEdit::Add(entry) => {
            if !list.ends_with('\n') {
                list.push_str(eol);
            }
            list.push_str(&indent_entry(entry, indent).replace('\n', eol));
            expected_entry = Some(entry.to_owned());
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
            expected_entry = Some(mapping);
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
    if let Some(entry) = &expected_entry {
        let expected = edit::read_mapping(entry).map_err(|e| settings_error(path, &e))?;
        let i = if added {
            count
        } else {
            index.expect("patch index")
        };
        if !matches!(actual.get(i), Some(Yaml::Mapping(value)) if *value == expected) {
            return Err(unsupported());
        }
        actual.remove(i);
    }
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

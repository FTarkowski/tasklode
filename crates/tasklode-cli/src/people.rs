use std::path::Path;

use clap::Subcommand;
use serde_json::json;
use tasklode_core::{
    Config, NewUser, UserKind, UserPatch, WriteError, add_user, list_users, update_user,
};

use crate::output::{emit, single_line};

#[derive(Subcommand)]
pub enum People {
    /// List people and their task counts across all boards
    List,
    /// Register a person or agent
    Add {
        id: String,
        #[arg(long)]
        name: Option<String>,
        /// Email used to match the member to Git's user.email
        #[arg(long)]
        email: Option<String>,
        #[arg(long, value_parser = parse_kind)]
        kind: UserKind,
    },
    /// Edit a person's name, email or kind
    Edit {
        id: String,
        #[arg(long, conflicts_with = "no_name")]
        name: Option<String>,
        #[arg(long)]
        no_name: bool,
        #[arg(long, conflicts_with = "no_email")]
        email: Option<String>,
        /// Remove the email address
        #[arg(long)]
        no_email: bool,
        #[arg(long, value_parser = parse_kind)]
        kind: Option<UserKind>,
    },
    /// Change a person's ID and update task assignments
    Rename { id: String, replacement: String },
    /// Remove a person
    Remove {
        id: String,
        /// Also remove this ID from task assignments
        #[arg(long)]
        clear: bool,
    },
}

fn parse_kind(value: &str) -> Result<UserKind, String> {
    match value {
        "human" => Ok(UserKind::Human),
        "agent" => Ok(UserKind::Agent),
        _ => Err("expected human or agent".into()),
    }
}

pub fn run(
    root: &Path,
    command: People,
    json: bool,
    actor: Option<&str>,
) -> Result<(), WriteError> {
    if let Some(id) = actor.filter(|_| matches!(command, People::Add { .. } | People::Edit { .. }))
    {
        tasklode_core::validate_actor(root, id)?;
    }
    let id = match command {
        People::List => {
            let people = list_users(root)?;
            return if json {
                emit(json!(people))
            } else {
                let mut lines = vec!["ID  KIND  TASKS  NAME".to_owned()];
                lines.extend(people.into_iter().map(|row| {
                    single_line(&format!(
                        "{}  {}  {}  {}",
                        row.user.id,
                        row.user.kind,
                        row.task_count,
                        row.user.name.as_deref().unwrap_or("-")
                    ))
                }));
                emit(lines.join("\n"))
            };
        }
        People::Add {
            id,
            name,
            kind,
            email,
        } => {
            add_user(
                root,
                &NewUser {
                    email,
                    id: id.clone(),
                    name,
                    kind,
                },
            )?;
            id
        }
        People::Edit {
            id,
            name,
            no_name,
            email,
            no_email,
            kind,
        } => {
            let patch = UserPatch {
                email: email.map(Some).or_else(|| no_email.then_some(None)),
                name: name.map(Some).or_else(|| no_name.then_some(None)),
                kind,
            };
            update_user(root, &id, &patch)?;
            id
        }
        People::Rename { id, replacement } => {
            Config::load(root)
                .map_err(WriteError::File)?
                .with_actor(root, actor)?
                .rename_user(root, &id, &replacement)?;
            replacement
        }
        People::Remove { id, clear } => {
            Config::load(root)
                .map_err(WriteError::File)?
                .with_actor(root, actor)?
                .remove_user(root, &id, clear)?;
            id
        }
    };
    if json {
        emit(json!({ "id": id }))
    } else {
        emit(single_line(&id))
    }
}

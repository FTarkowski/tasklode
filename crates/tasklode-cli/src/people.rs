use std::io::{self, IsTerminal, Write};
use std::path::Path;

use clap::{Args, Subcommand};
use serde_json::json;
use tasklode_core::{
    Config, EMAIL_PRIVACY, NewUser, UserImportSelection, UserKind, UserPatch, WriteError, add_user,
    import_users, list_users, plan_user_import, update_user,
};

use crate::output::{emit, single_line};

#[derive(Subcommand)]
pub enum People {
    /// List people and their task counts across all boards
    List,
    /// Register a person or agent
    #[command(after_help = "Example: tasklode user add @helper --kind agent")]
    Add {
        id: String,
        #[arg(long)]
        name: Option<String>,
        /// Email used to match the member to Git's user.email
        #[arg(long)]
        email: Option<String>,
        #[arg(long, value_parser = parse_kind)]
        kind: UserKind,
        #[command(flatten)]
        forge: ForgeArgs,
    },
    /// Edit a person's name, email, kind or forge usernames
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
        #[command(flatten)]
        forge: ForgeArgs,
    },
    /// Register authors from local Git history
    Import {
        #[arg(long, required = true)]
        from_git: bool,
        /// Show the proposed members without writing
        #[arg(long)]
        dry_run: bool,
        /// Import every member without an email address
        #[arg(long)]
        no_emails: bool,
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

#[derive(Args)]
pub struct ForgeArgs {
    /// GitHub username
    #[arg(long, conflicts_with = "no_github")]
    github: Option<String>,
    /// Leave the GitHub username unset or clear it
    #[arg(long)]
    no_github: bool,
    /// GitLab username
    #[arg(long, conflicts_with = "no_gitlab")]
    gitlab: Option<String>,
    /// Leave the GitLab username unset or clear it
    #[arg(long)]
    no_gitlab: bool,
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
    if let Some(id) = actor.filter(|_| {
        matches!(
            command,
            People::Add { .. } | People::Edit { .. } | People::Import { .. }
        )
    }) {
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
            forge,
        } => {
            if email.is_some() {
                eprintln!("{EMAIL_PRIVACY}");
            }
            add_user(
                root,
                &NewUser {
                    email,
                    id: id.clone(),
                    name,
                    kind,
                    github: forge.github,
                    gitlab: forge.gitlab,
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
            forge,
        } => {
            if email.is_some() {
                eprintln!("{EMAIL_PRIVACY}");
            }
            let patch = UserPatch {
                email: email.map(Some).or_else(|| no_email.then_some(None)),
                name: name.map(Some).or_else(|| no_name.then_some(None)),
                kind,
                github: forge
                    .github
                    .map(Some)
                    .or_else(|| forge.no_github.then_some(None)),
                gitlab: forge
                    .gitlab
                    .map(Some)
                    .or_else(|| forge.no_gitlab.then_some(None)),
            };
            update_user(root, &id, &patch)?;
            id
        }
        People::Import {
            dry_run, no_emails, ..
        } => return run_import(root, dry_run, no_emails, json),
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

fn run_import(root: &Path, dry_run: bool, no_emails: bool, json: bool) -> Result<(), WriteError> {
    eprintln!("{EMAIL_PRIVACY}");
    let plan = plan_user_import(root)?;
    if dry_run {
        if json {
            let rows: Vec<_> = plan
                .iter()
                .map(|candidate| {
                    let mut row = serde_json::json!(candidate);
                    row["keep_email"] = (!no_emails && candidate.noreply).into();
                    row
                })
                .collect();
            return emit(serde_json::json!(rows));
        }
        if plan.is_empty() {
            return emit("No new Git authors to import.");
        }
        for candidate in plan {
            let user = candidate.user;
            let action = match (no_emails, candidate.noreply) {
                (true, _) => "omit",
                (false, true) => "noreply; keep",
                (false, false) => "personal email; ask before keeping",
            };
            let email = user
                .email
                .map(|email| format!("{email} ({action})"))
                .unwrap_or_else(|| "-".into());
            emit(single_line(&format!(
                "{}  {}  {}  GitHub: {}",
                user.id,
                user.name.as_deref().unwrap_or("-"),
                email,
                user.github.as_deref().unwrap_or("-")
            )))?;
        }
        return Ok(());
    }

    let stdin = io::stdin();
    let interactive = stdin.is_terminal() && io::stderr().is_terminal();
    let mut selected = Vec::new();
    for candidate in plan {
        let user = candidate.user;
        let mut keep_email = !no_emails && candidate.noreply;
        if !no_emails
            && !candidate.noreply
            && let Some(email) = &user.email
        {
            if interactive {
                eprint!(
                    "{}",
                    single_line(&format!(
                        "Keep personal email {email} for {}? [y/N] ",
                        user.id
                    ))
                );
                io::stderr()
                    .flush()
                    .map_err(|error| WriteError::File(format!("stderr: {error}")))?;
                let mut answer = String::new();
                stdin
                    .read_line(&mut answer)
                    .map_err(|error| WriteError::File(format!("stdin: {error}")))?;
                keep_email = matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes");
            } else {
                eprintln!(
                    "Omitting personal email for {} without interactive confirmation.",
                    user.id
                );
            }
        }
        selected.push(UserImportSelection {
            id: user.id,
            name: user.name,
            email: user.email,
            keep_email,
        });
    }
    let imported = import_users(root, selected)?;
    if json {
        emit(serde_json::json!({ "imported": imported }))
    } else if imported.is_empty() {
        emit("No new Git authors to import.")
    } else {
        emit(format!("Imported {}", imported.join(", ")))
    }
}

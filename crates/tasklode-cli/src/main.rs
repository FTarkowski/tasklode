mod args;
mod boards;
mod output;
mod people;
mod service;
mod setup;
mod setup_ignore;
mod status;
mod update;

use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{CommandFactory, FromArgMatches};
use serde_json::json;
use tasklode_core::{
    AdoptReport, CardPosition, Config, Direction, ImportFormat, ImportReport, LinkChange, LinkKind,
    NewNote, NewTask, TaskFields, TaskPatch, WriteError, tag_changes,
};
use tasklode_server::Repositories;

use args::{BoardConfig, Body, Cli, Command, Edit, Priority, PriorityDirection};
use output::{emit, report_error, task_json, task_message};

fn main() -> ExitCode {
    let mut command = args::with_leaf_help(Cli::command());
    let parsed = command
        .try_get_matches_from_mut(std::env::args_os())
        .and_then(|mut matches| {
            let mut current = &matches;
            let mut target = &command;
            while let Some((name, subcommand)) = current.subcommand() {
                if name == "help" {
                    return Err(target
                        .clone()
                        .try_get_matches_from([target.get_name(), "--help"])
                        .expect_err("clap returns help as a display error"));
                }
                target = target
                    .find_subcommand(name)
                    .expect("clap matched a configured subcommand");
                current = subcommand;
            }
            Cli::from_arg_matches_mut(&mut matches)
        });
    let cli = match parsed {
        Ok(cli) => cli,
        Err(e) if e.use_stderr() => {
            let message = e.to_string();
            let json = std::env::args_os()
                .skip(1)
                .take_while(|arg| arg != "--")
                .any(|arg| arg == "--json");
            report_error(
                json,
                "invalid",
                message
                    .split("\n\n")
                    .next()
                    .unwrap_or(&message)
                    .trim_start_matches("error: "),
            );
            if !json && e.kind() == ErrorKind::InvalidSubcommand {
                if let Some(ContextValue::Strings(commands)) =
                    e.get(ContextKind::SuggestedSubcommand)
                    && let Some(command) = commands.last()
                {
                    eprintln!("Did you mean '{command}'?");
                }
                eprintln!("Run 'tasklode help' to see available commands.");
            }
            return ExitCode::from(2);
        }
        Err(e) => e.exit(),
    };
    let json = cli.json;
    match run(cli) {
        Ok(code) => code,
        Err(e) => {
            let (code, exit) = match &e {
                WriteError::NotFound(_) => ("not_found", 1),
                WriteError::Invalid(_) => ("invalid", 1),
                WriteError::Refused(m) if m.starts_with("rule:") => ("rule", 1),
                WriteError::Refused(m) if m.starts_with("locked:") => ("locked", 1),
                WriteError::Refused(_) => ("refused", 1),
                WriteError::Busy(_) => ("busy", 1),
                WriteError::File(_) => ("file", 1),
                WriteError::Conflict(_) | WriteError::ClaimConflict(_) => ("conflict", 3),
            };
            report_error(json, code, &e.to_string());
            ExitCode::from(exit)
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, WriteError> {
    let Cli {
        root,
        board,
        json,
        actor,
        no_open,
        status,
        command,
    } = cli;
    if status && command.is_some() {
        return Err(WriteError::Invalid(
            "--status is an alias for the status command and cannot be combined with a command"
                .into(),
        ));
    }
    let command = command.or(status.then_some(Command::Status));
    if command.is_none() || matches!(command, Some(Command::Setup(_))) {
        if actor.is_some() {
            return Err(WriteError::Invalid(
                "startup and setup do not accept --as".into(),
            ));
        }
        let explicit_root = root.is_some();
        let root = root
            .map(Ok)
            .unwrap_or_else(std::env::current_dir)
            .map_err(|error| WriteError::File(error.to_string()))?;
        if command.is_none() && root.join(".tasklode/config.yml").is_file() {
            return launch(
                single(root),
                service::single_port(None),
                false,
                json,
                !no_open,
                None,
            );
        }
        let options = match command {
            Some(Command::Setup(options)) => options,
            _ => args::SetupArgs::default(),
        };
        if options.undo {
            tasklode_core::Setup::undo(&root, options.force)?;
            emit("Setup undone.")?;
            return Ok(ExitCode::SUCCESS);
        }
        let interactive = io::stdin().is_terminal() && io::stdout().is_terminal();
        if let Some(board) = setup::run(&root, explicit_root, &options, interactive)?
            && !options.no_serve
        {
            return launch(
                single(root),
                0,
                false,
                json,
                interactive && !no_open,
                Some(&board),
            );
        }
        return Ok(ExitCode::SUCCESS);
    }
    let command = command.unwrap();
    if matches!(command, Command::Status) {
        if actor.is_some() {
            return Err(WriteError::Invalid("status does not accept --as".into()));
        }
        status::run(root, json)?;
        return Ok(ExitCode::SUCCESS);
    }
    if matches!(command, Command::Version) {
        if json {
            emit(json!({"version": env!("CARGO_PKG_VERSION")}))?;
        } else {
            emit(Cli::command().render_version().trim_end())?;
        }
        return Ok(ExitCode::SUCCESS);
    }
    if matches!(command, Command::Agents) {
        emit(args::AGENT_HELP.trim_end())?;
        return Ok(ExitCode::SUCCESS);
    }
    if let Command::SelfUpdate {
        check,
        version,
        no_restart,
    } = command
    {
        if actor.is_some() {
            return Err(WriteError::Invalid(
                "self-update does not accept --as".into(),
            ));
        }
        update::run(check, version, no_restart, json)
            .map_err(|e| WriteError::File(format!("self-update: {e}")))?;
        return Ok(ExitCode::SUCCESS);
    }
    if let Command::Service(action) = command {
        if actor.is_some() {
            return Err(WriteError::Invalid("service does not accept --as".into()));
        }
        service::run(action, root, json)
            .map_err(|error| WriteError::File(format!("service: {error}")))?;
        return Ok(ExitCode::SUCCESS);
    }
    if let Command::Serve {
        port,
        read_only,
        all: true,
    } = command
    {
        if actor.is_some() {
            return Err(WriteError::Invalid(
                "--as requires a writing command".into(),
            ));
        }
        let file = service::repo_file().map_err(|error| WriteError::File(error.to_string()))?;
        let open = !no_open && io::stdin().is_terminal() && io::stdout().is_terminal();
        return launch(
            Repositories::All(file),
            port.unwrap_or(service::DEFAULT_PORT),
            read_only,
            json,
            open,
            None,
        );
    }
    let root = match root {
        Some(dir) => dir,
        None => {
            let cwd = std::env::current_dir().map_err(|e| WriteError::File(e.to_string()))?;
            if matches!(command, Command::Init { .. }) {
                cwd
            } else {
                match cwd.ancestors().find(|dir| dir.join(".tasklode").is_dir()) {
                    Some(dir) => dir.to_path_buf(),
                    None if matches!(command, Command::Serve { .. }) => cwd,
                    None => {
                        return Err(WriteError::NotFound(format!(
                            "no .tasklode/ found above {}",
                            cwd.display()
                        )));
                    }
                }
            }
        }
    };
    if let Command::Init { prefix } = command {
        if actor.is_some() {
            return Err(WriteError::Invalid("init does not accept --as".into()));
        }
        let board = board.as_deref().unwrap_or(".tasklode/boards/main");
        return init(&root, board, &prefix, json);
    }
    if actor.is_some()
        && matches!(
            command,
            Command::List(_)
                | Command::Show { .. }
                | Command::Next { claim: false, .. }
                | Command::Validate
                | Command::Serve { .. }
                | Command::User(
                    people::People::List | people::People::Import { dry_run: true, .. }
                )
                | Command::Priority(_)
                | Command::Config(_)
        )
    {
        return Err(WriteError::Invalid(
            "--as requires a writing command".into(),
        ));
    }
    if actor.is_none()
        && matches!(
            command,
            Command::Claim { .. } | Command::Next { claim: true, .. } | Command::Handoff { .. }
        )
    {
        return Err(WriteError::Invalid(
            "claim and handoff require --as @member".into(),
        ));
    }
    if let Command::Renumber { dry_run } = command {
        let config = Config::load(&root)
            .map_err(WriteError::File)?
            .with_actor(&root, actor.as_deref())?;
        let changes = config.renumber(&root, dry_run)?;
        if json {
            emit(json!(changes))?;
        } else if changes.is_empty() {
            emit("No duplicate task IDs.")?;
        } else {
            for change in changes {
                let action = if dry_run {
                    "would be renumbered"
                } else {
                    "renumbered"
                };
                emit(output::single_line(&format!(
                    "{} duplicate {action} to {} ({})",
                    change.old_id, change.new_id, change.old_path
                )))?;
            }
        }
        return Ok(ExitCode::SUCCESS);
    }
    if matches!(
        command,
        Command::Adopt { dry_run: false, .. }
            | Command::Import { dry_run: false, .. }
            | Command::New(_)
            | Command::Next { claim: true, .. }
            | Command::Config(_)
            | Command::Priority(
                Priority::Add { .. }
                    | Priority::Rename { .. }
                    | Priority::Move { .. }
                    | Priority::Remove { .. }
            )
            | Command::User(
                people::People::Add { .. }
                    | people::People::Edit { .. }
                    | people::People::Rename { .. }
                    | people::People::Remove { .. }
                    | people::People::Import { dry_run: false, .. }
            )
    ) && root.join(".tasklode/config.yml").is_file()
    {
        if actor.is_some() && matches!(command, Command::Adopt { .. }) {
            return Err(WriteError::Invalid("adopt does not accept --as".into()));
        }
        Config::load(&root)
            .map_err(WriteError::File)?
            .with_actor(&root, actor.as_deref())?
            .renumber(&root, false)?;
    }
    if let Command::Adopt {
        folder,
        dry_run,
        status,
    } = command
    {
        if actor.is_some() {
            return Err(WriteError::Invalid("adopt does not accept --as".into()));
        }
        let config = Config::load(&root).map_err(WriteError::File)?;
        return report_adoption(
            &config.adopt(&root, &folder, status.as_deref(), dry_run)?,
            json,
        );
    }
    if let Command::User(people) = command {
        people::run(&root, people, json, actor.as_deref())?;
        return Ok(ExitCode::SUCCESS);
    }
    if let Command::Board(board) = command {
        if actor.is_some() {
            return Err(WriteError::Invalid(
                "board commands do not accept --as".into(),
            ));
        }
        boards::run(&root, board, json)?;
        return Ok(ExitCode::SUCCESS);
    }
    if let Command::Config(settings) = command {
        match settings {
            BoardConfig::Name { name, .. } => {
                Config::set_project_name(&root, name.as_deref().unwrap_or_default())?;
            }
            BoardConfig::IdPrefix { prefix } => Config::set_id_prefix(&root, &prefix)?,
            BoardConfig::DoneStatuses { statuses } => {
                let config = Config::load(&root).map_err(WriteError::File)?;
                Config::set_done_statuses(
                    &root,
                    board.as_deref().or_else(|| config.default_board_id()),
                    &statuses,
                )?;
            }
        }
        return Ok(ExitCode::SUCCESS);
    }
    if let Command::Serve {
        port, read_only, ..
    } = command
    {
        return launch(
            single(root),
            service::single_port(port),
            read_only,
            json,
            false,
            None,
        );
    }
    if matches!(command, Command::Validate) {
        return validate(&root, json);
    }
    let config = Config::load(&root)
        .map_err(WriteError::File)?
        .with_actor(&root, actor.as_deref())?;
    if let Command::Priority(priority) = command {
        let scope = board.as_deref().or_else(|| config.default_board_id());
        let options = scope
            .map(|id| config.board_options(id))
            .transpose()?
            .unwrap_or(&config.defaults);
        match priority {
            Priority::List => {
                if json {
                    emit(json!(
                        options
                            .priorities
                            .iter()
                            .map(|name| json!({
                                "name": name,
                                "color": options.priority_colors.get(name),
                                "animate": options.priority_animations.get(name)
                            }))
                            .collect::<Vec<_>>()
                    ))?;
                } else {
                    for name in &options.priorities {
                        let mut line = name.clone();
                        if let Some(color) = options.priority_colors.get(name) {
                            line.push_str("  ");
                            line.push_str(color);
                        }
                        if let Some(animate) = options.priority_animations.get(name) {
                            line.push_str(if *animate {
                                "  animate=true"
                            } else {
                                "  animate=false"
                            });
                        }
                        emit(output::single_line(&line))?;
                    }
                }
            }
            Priority::Add {
                name,
                color,
                animate,
            } => {
                Config::add_priority(&root, scope, &name, color.as_deref(), animate)?;
            }
            Priority::Rename {
                name,
                new_name,
                color,
                clear_color,
                animate,
                clear_animation,
            } => {
                let color = if clear_color {
                    Some(None)
                } else {
                    color.as_deref().map(Some)
                };
                let animate = animate
                    .map(Some)
                    .or_else(|| clear_animation.then_some(None));
                Config::rename_priority(&root, scope, &name, &new_name, color, animate)?;
            }
            Priority::Move { name, direction } => Config::move_priority(
                &root,
                scope,
                &name,
                match direction {
                    PriorityDirection::Up => Direction::Left,
                    PriorityDirection::Down => Direction::Right,
                },
            )?,
            Priority::Remove { name, clear } => {
                Config::remove_priority(&root, scope, &name, clear)?
            }
        }
        return Ok(ExitCode::SUCCESS);
    }
    let env_board = std::env::var_os("TASKLODE_BOARD");
    let selected_board = match (&board, &env_board) {
        (Some(board), _) => Some(board.as_str()),
        (None, Some(board)) => Some(board.to_str().ok_or_else(|| {
            WriteError::Invalid("TASKLODE_BOARD must be a UTF-8 board ID".into())
        })?),
        (None, None) => None,
    };
    let board = selected_board
        .or_else(|| config.default_board_id())
        .ok_or_else(|| WriteError::Invalid(".tasklode/config.yml: no boards configured".into()))?;
    let active_task = |id: &str| config.resolve_task_location(&root, selected_board, id, false);
    match command {
        Command::Import {
            file,
            format,
            dry_run,
            status,
        } => {
            let format = import_format(&format);
            return report_import(
                config.import(&root, board, &file, format, status.as_deref(), dry_run)?,
                json,
            );
        }
        Command::List(filter) => {
            let mut board = config
                .load_board_with_archive_state(&root, board, filter.archived)
                .ok_or_else(|| WriteError::NotFound(format!("no board `{board}`")))?;
            board.cards.retain(|c| {
                (filter.status.is_empty() || filter.status.contains(&c.status))
                    && filter
                        .assignee
                        .as_ref()
                        .is_none_or(|a| c.assignees.contains(a))
                    && filter.tag.as_ref().is_none_or(|t| c.tags.contains(t))
                    && filter
                        .priority
                        .as_ref()
                        .is_none_or(|p| c.priority.as_ref() == Some(p))
            });
            if let Some(fields) = filter.fields {
                let fields = output::parse_fields(&fields, false)?;
                let rows: Vec<_> = board
                    .cards
                    .iter()
                    .map(|card| output::project(&json!(card), &fields))
                    .collect();
                if json {
                    emit(json!(rows))?;
                } else {
                    emit(output::projected_table(&rows, &fields))?;
                }
            } else if json {
                emit(json!(board.cards))?;
            } else {
                emit(output::table(&board.cards))?;
            }
        }
        Command::Show {
            id,
            fields,
            body_only,
        } => {
            let fields = fields
                .as_deref()
                .map(|value| output::parse_fields(value, true))
                .transpose()?;
            let (board, task) = config.show_task(&root, selected_board, &id)?;
            output::show(board, &task, json, fields.as_deref(), body_only)?;
        }
        Command::Link {
            id,
            after: Some(after),
            before: Some(before),
            ..
        } => {
            let (board, card) = active_task(&id)?;
            config.insert_link(&root, board, &card.id, &after, &before, env_board.is_some())?;
            if json {
                emit(task_json(
                    board,
                    json!(config.task_details(&root, board, &card.id)?),
                ))?;
            } else {
                emit(task_message(
                    board,
                    &card.id,
                    &card.title,
                    &format!("inserted between {after} and {before}"),
                ))?;
            }
        }
        command @ (Command::Link { .. } | Command::Unlink { .. }) => {
            let remove = matches!(command, Command::Unlink { .. });
            let (id, links) = match command {
                Command::Link { id, links, .. } | Command::Unlink { id, links } => (id, links),
                _ => unreachable!(),
            };
            let (kind, ids) = if !links.blocked_by.is_empty() {
                (LinkKind::BlockedBy, links.blocked_by)
            } else if !links.next.is_empty() {
                (LinkKind::NextSteps, links.next)
            } else {
                return Err(WriteError::Invalid(
                    "supply --blocked-by, --next or an insertion".into(),
                ));
            };
            let (board, card) = active_task(&id)?;
            config.change_links(
                &root,
                board,
                &card.id,
                None,
                &LinkChange { kind, ids, remove },
            )?;
            if json {
                emit(task_json(
                    board,
                    json!(config.task_details(&root, board, &card.id)?),
                ))?;
            } else {
                let message = if remove {
                    "links removed"
                } else {
                    "links added"
                };
                emit(task_message(board, &card.id, &card.title, message))?;
            }
        }
        Command::Next {
            claim,
            assignee,
            status,
            fields,
        } => {
            let fields = fields
                .as_deref()
                .map(|value| output::parse_fields(value, true))
                .transpose()?;
            let board_data = config
                .load_board(&root, board)
                .ok_or_else(|| WriteError::NotFound(format!("no board `{board}`")))?;
            let options = config.board_options(board)?;
            for id in &status {
                if !options.statuses.iter().any(|column| column.id == *id) {
                    return Err(WriteError::Invalid(format!("unknown status `{id}`")));
                }
            }
            let requested = if status.is_empty() {
                options.agent_queue.columns.as_deref()
            } else {
                Some(status.as_slice())
            };
            let eligible: Vec<_> = match requested {
                Some(columns) => columns
                    .iter()
                    .filter(|id| !options.done_statuses.contains(id))
                    .collect(),
                None => options
                    .statuses
                    .iter()
                    .map(|column| &column.id)
                    .find(|id| !options.done_statuses.contains(id))
                    .into_iter()
                    .collect(),
            };
            let Some(task) = board_data
                .cards
                .iter()
                .filter(|card| {
                    assignee
                        .as_ref()
                        .is_none_or(|id| card.assignees.contains(id))
                })
                .filter(|card| card.has_started())
                .filter(|card| !options.agent_queue.respect_blocked_by || card.ready)
                .filter_map(|card| {
                    let column = eligible.iter().position(|id| **id == card.status)?;
                    if claim
                        && matches!(
                            options.claim_target(card),
                            Err(WriteError::ClaimConflict(_))
                        )
                    {
                        return None;
                    }
                    let priority = options
                        .priorities
                        .iter()
                        .position(|value| Some(value) == card.priority.as_ref());
                    Some(((column, priority.unwrap_or(usize::MAX)), card))
                })
                // The board already orders ties within a column by rank, then ID.
                .min_by_key(|(key, _)| *key)
                .map(|(_, card)| card)
            else {
                report_error(json, "no_work", "no task");
                return Ok(ExitCode::FAILURE);
            };
            let task = if claim {
                config.claim_task(&root, board, task)?
            } else {
                config.task_details(&root, board, &task.id)?
            };
            output::show(board, &task, json, fields.as_deref(), false)?;
        }
        Command::Claim { id } => {
            let (board, current) = active_task(&id)?;
            let claimed = config.claim_task(&root, board, &current)?;
            if json {
                emit(task_json(board, json!(claimed)))?;
            } else {
                emit(task_message(
                    board,
                    &claimed.card.id,
                    &claimed.card.title,
                    &format!("claimed in {}", claimed.card.status),
                ))?;
            }
        }
        Command::Handoff {
            id,
            done,
            checked,
            not_checked,
            ask,
            status,
        } => {
            let (board, current) = active_task(&id)?;
            let entries: Vec<_> = [
                ("Done", &done),
                ("Checked", &checked),
                ("Not checked", &not_checked),
                ("Needs your decision", &ask),
            ]
            .into_iter()
            .flat_map(|(label, values)| values.iter().map(move |value| (label, value.as_str())))
            .collect();
            let task = config.handoff_task(&root, board, &current, &entries, status.as_deref())?;
            if json {
                emit(task_json(board, json!(task)))?;
            } else {
                emit(task_message(
                    board,
                    &task.card.id,
                    &task.card.title,
                    &format!("handoff saved in {}", task.card.status),
                ))?;
            }
        }
        Command::New(new) => {
            let status = match new.status {
                Some(status) => status,
                None => config.board_options(board)?.first_status()?.to_owned(),
            };
            let task = NewTask {
                title: new.title,
                status,
                priority: new.priority,
                area: new.area,
                assignees: new.assignee,
                tags: new.tag,
                due: new.due,
                body: read_body(new.body)?,
                description: None,
            };
            let created = config.create_task(&root, board, &task)?;
            let title = task.title.trim();
            if json {
                emit(
                    json!({ "id": created.id, "path": created.path, "board": board, "title": title }),
                )?;
            } else {
                emit(task_message(
                    board,
                    &created.id,
                    title,
                    &format!("created {}", created.path),
                ))?;
            }
        }
        Command::Move {
            id,
            status,
            before,
            top,
            ..
        } => {
            let (board, card) = active_task(&id)?;
            let id = &card.id;
            let before = before
                .as_deref()
                .map(|id| config.resolve_task_location(&root, Some(board), id, false))
                .transpose()?
                .map(|(_, card)| card.id);
            let position = before.as_deref().map_or(
                if top {
                    CardPosition::Top
                } else {
                    CardPosition::Bottom
                },
                CardPosition::Before,
            );
            let previous = config.move_card(&root, board, id, &status, position)?;
            if json {
                emit(
                    json!({ "id": id, "status": status, "previous_status": previous, "board": board, "title": card.title }),
                )?;
            } else {
                let message = if previous != status {
                    format!("status {previous} -> {status}")
                } else {
                    format!("order updated in {status}")
                };
                emit(task_message(board, id, &card.title, &message))?;
            }
        }
        Command::Schedule {
            id,
            at,
            to,
            from,
            clear,
        } => {
            let (board, card) = active_task(&id)?;
            let current = config.task_details(&root, board, &card.id)?;
            let mut moves = current.card.scheduled_moves.clone();
            if clear {
                moves.clear();
            } else if let (Some(at), Some(to)) = (at, to) {
                moves.push(tasklode_core::ScheduledMove { at, to, from });
            }
            let updated = config.edit_task(
                &root,
                board,
                &card.id,
                &TaskPatch {
                    version: current.card.version.clone(),
                    fields: Some(TaskFields {
                        scheduled_moves: Some(moves),
                        ..Default::default()
                    }),
                    body: None,
                },
            )?;
            if json {
                emit(task_json(board, json!(updated)))?;
            } else {
                emit(output::edit_summary(board, &current, &updated))?;
            }
        }
        Command::Edit(edit) => {
            let (board, card) = active_task(&edit.id)?;
            edit_task(&config, &root, board, &card.id, edit, json)?;
        }
        Command::Note { id, text, author } => {
            let (board, card) = active_task(&id)?;
            let id = card.id;
            let current = config.task_details(&root, board, &id)?;
            let task = config.add_note(
                &root,
                board,
                &id,
                &NewNote {
                    version: current.card.version,
                    text,
                    author,
                },
            )?;
            if json {
                emit(task_json(board, json!(task)))?;
            } else {
                emit(task_message(board, &id, &task.card.title, "note added"))?;
            }
        }
        Command::Archive { id } => {
            let (board, card) = active_task(&id)?;
            config.archive_task(&root, board, &card.id)?;
            if json {
                emit(
                    json!({ "id": card.id, "archived": true, "board": board, "title": card.title }),
                )?;
            } else {
                emit(task_message(board, &card.id, &card.title, "archived"))?;
            }
        }
        Command::Restore { id } => {
            let (board, card) = config.resolve_task_location(&root, selected_board, &id, true)?;
            let status = config.restore_task(&root, board, &card.id)?;
            if json {
                emit(
                    json!({ "id": card.id, "status": status, "archived": false, "board": board, "title": card.title }),
                )?;
            } else {
                emit(task_message(
                    board,
                    &card.id,
                    &card.title,
                    &format!("restored to {status}"),
                ))?;
            }
        }
        Command::Init { .. }
        | Command::Setup(_)
        | Command::Agents
        | Command::Version
        | Command::Status
        | Command::Board(_)
        | Command::Adopt { .. }
        | Command::Serve { .. }
        | Command::Service(_)
        | Command::SelfUpdate { .. }
        | Command::Validate
        | Command::Renumber { .. }
        | Command::User(_)
        | Command::Config(_)
        | Command::Priority(_) => {
            unreachable!()
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn import_format(format: &str) -> ImportFormat {
    ImportFormat::ALL
        .into_iter()
        .find_map(|(name, adapter)| (name == format).then_some(adapter))
        .expect("clap validates the format")
}

fn edit_task(
    config: &Config,
    root: &Path,
    board: &str,
    id: &str,
    edit: Edit,
    json: bool,
) -> Result<(), WriteError> {
    let body = read_body(edit.body)?;
    let current = config.task_details(root, board, id)?;
    let task_error = |e| match e {
        WriteError::Invalid(message) => {
            WriteError::Invalid(format!("{}: {message}", current.card.path))
        }
        e => e,
    };
    let tags =
        tag_changes(&current.card.tags, &edit.add_tag, &edit.remove_tag).map_err(task_error)?;
    let patch = TaskPatch {
        version: edit.version.unwrap_or_else(|| current.card.version.clone()),
        fields: Some(TaskFields {
            title: edit.title,
            area: edit.area.map(Some).or_else(|| edit.no_area.then_some(None)),
            status: edit.status,
            priority: edit
                .priority
                .map(Some)
                .or_else(|| edit.no_priority.then_some(None)),
            assignees: edit.assignee.or_else(|| edit.no_assignees.then(Vec::new)),
            tags,
            start: edit
                .start
                .map(Some)
                .or_else(|| edit.no_start.then_some(None)),
            scheduled_moves: None,
            due: edit.due.map(Some).or_else(|| edit.no_due.then_some(None)),
        }),
        body,
    };
    let updated = config
        .edit_task(root, board, id, &patch)
        .map_err(|e| match e {
            // The task existed when its version was read.
            WriteError::NotFound(_) => WriteError::Conflict(root.join(&current.card.path)),
            e => task_error(e),
        })?;
    if json {
        emit(task_json(board, json!(updated)))
    } else {
        emit(output::edit_summary(board, &current, &updated))
    }
}

fn read_body(body: Body) -> Result<Option<String>, WriteError> {
    let Some(path) = body.body_file else {
        return Ok(body.body);
    };
    let body = if path == Path::new("-") {
        let mut text = String::new();
        io::stdin().read_to_string(&mut text).map(|_| text)
    } else {
        std::fs::read_to_string(&path)
    };
    body.map(Some)
        .map_err(|e| WriteError::File(format!("{}: {e}", path.display())))
}

fn init(root: &Path, board: &str, prefix: &str, json: bool) -> Result<ExitCode, WriteError> {
    let Some(created) = Config::init(root, board, prefix)? else {
        report_error(
            json,
            "refused",
            &format!(
                "{} already exists",
                root.join(".tasklode/config.yml").display()
            ),
        );
        return Ok(ExitCode::from(2));
    };
    let next = ["tasklode validate", "tasklode serve"];
    if json {
        emit(
            json!({ "board": tasklode_core::portable_path(Path::new(board))?, "created": created, "next": next }),
        )?;
    } else {
        for path in created {
            emit(format!(
                "Created {}",
                output::single_line(&path.to_string_lossy())
            ))?;
        }
        emit("Next, run `tasklode validate` and `tasklode serve` from the repository root.")?;
    }
    Ok(ExitCode::SUCCESS)
}

fn validate(root: &Path, json: bool) -> Result<ExitCode, WriteError> {
    let (tasks, boards, problems, checks) = match Config::load_with_diagnostic(root) {
        Ok(config) => {
            let (tasks, problems, checks) = config.validate_tasks(root);
            (tasks, config.boards.len(), problems, checks)
        }
        Err(problem) => (0, 0, vec![problem], Vec::new()),
    };
    let ok = problems.is_empty() && checks.iter().all(|problem| problem.warning);
    if json && !ok {
        report_error(
            true,
            "invalid",
            "validation failed; see problems in the report",
        );
    } else {
        for problem in &problems {
            output::text_error(&format!("{}: {}", problem.path, problem.error));
        }
        for problem in &checks {
            let message = format!("{}: {}", problem.path, problem.error);
            if problem.warning {
                eprintln!("warning: {}", output::single_line(&message));
            } else {
                output::text_error(&message);
            }
        }
    }
    if json {
        let mut problems: Vec<_> = problems.iter().map(|problem| json!(problem)).collect();
        problems.extend(checks.iter().map(|problem| json!(problem)));
        emit(json!({ "ok": ok, "tasks": tasks, "problems": problems }))?;
    } else if ok {
        emit(format!("ok: {tasks} tasks in {boards} boards"))?;
    }
    Ok(ExitCode::from(u8::from(!ok)))
}

fn report_import(report: ImportReport, json: bool) -> Result<ExitCode, WriteError> {
    let code = u8::from(!report.problems.is_empty());
    if json {
        emit(json!(report))?;
        if code != 0 {
            report_error(
                true,
                "invalid",
                "import failed for some items; see problems in the report",
            );
        }
    } else {
        let action = if report.dry_run {
            "Would create"
        } else {
            "Created"
        };
        emit(format!(
            "{action} {} task(s)",
            report.columns.values().sum::<usize>()
        ))?;
        for (column, count) in &report.columns {
            emit(output::single_line(&format!("  {column}: {count}")))?;
        }
        import_diagnostics(&report)?;
    }
    Ok(ExitCode::from(code))
}

fn import_diagnostics(report: &ImportReport) -> Result<(), WriteError> {
    let line = |message: String| {
        emit(
            output::single_line(&message)
                .chars()
                .take(80)
                .collect::<String>(),
        )
    };
    for column in &report.unknown_columns {
        line(format!(
            "Line {}: unknown CSV column {column:?}",
            report.header_line
        ))?;
    }
    for (issues, label) in [
        (&report.skipped, " skipped"),
        (&report.warnings, " warning"),
        (&report.problems, ""),
    ] {
        for issue in issues {
            line(format!("Line {}{label}: {}", issue.line, issue.reason))?;
        }
    }
    Ok(())
}

fn report_adoption(report: &AdoptReport, json: bool) -> Result<ExitCode, WriteError> {
    let code = if report.conflict {
        3
    } else {
        u8::from(!report.problems.is_empty())
    };
    if json {
        emit(json!(report))?;
        if code != 0 {
            report_error(
                true,
                if report.conflict {
                    "conflict"
                } else {
                    "invalid"
                },
                "adoption failed; see problems in the report",
            );
        }
    } else {
        for problem in &report.problems {
            output::text_error(&format!("{}: {}", problem.path, problem.error));
        }
        let verb = if report.dry_run { "would add" } else { "added" };
        for change in &report.changes {
            let fields: Vec<_> = change
                .added
                .iter()
                .map(|(key, value)| format!("{key}: {value}"))
                .collect();
            emit(output::single_line(&format!(
                "{}: {verb} {}",
                change.path,
                fields.join(", ")
            )))?;
        }
        for skipped in &report.skipped {
            emit(output::single_line(&format!(
                "{}: skipped ({})",
                skipped.path, skipped.error
            )))?;
        }
    }
    Ok(ExitCode::from(code))
}

fn single(root: PathBuf) -> Repositories {
    Repositories::Single(Arc::new(root))
}

fn launch(
    repos: Repositories,
    port: u16,
    read_only: bool,
    json: bool,
    open: bool,
    board: Option<&str>,
) -> Result<ExitCode, WriteError> {
    #[cfg(windows)]
    let mut log = if matches!(repos, Repositories::All(_)) {
        std::env::var_os("TASKLODE_SERVICE_LOG")
            .map(|path| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
            })
            .transpose()
            .map_err(|error| WriteError::File(format!("service log: {error}")))?
    } else {
        None
    };
    #[cfg(windows)]
    if let Some(log) = log.as_mut() {
        let result = serve(repos, port, read_only, json, open, board, log);
        if let Err(error) = &result {
            let _ = writeln!(log, "error: serve: {error}");
        }
        return result
            .map(|()| ExitCode::SUCCESS)
            .map_err(|error| WriteError::File(format!("serve: {error}")));
    }
    serve(repos, port, read_only, json, open, board, &mut io::stdout())
        .map_err(|error| WriteError::File(format!("serve: {error}")))?;
    Ok(ExitCode::SUCCESS)
}

#[tokio::main]
async fn serve(
    repos: Repositories,
    port: u16,
    read_only: bool,
    json: bool,
    open: bool,
    board: Option<&str>,
    out: &mut impl Write,
) -> io::Result<()> {
    tasklode_server::serve(repos, port, read_only, |port| {
        let mut url = service::url(port);
        if let Some(board) = board {
            url.push_str("?board=");
            url.push_str(board);
        }
        let line = if json {
            json!({ "url": url, "read_only": read_only }).to_string()
        } else if board.is_some() {
            format!("Board: {url}")
        } else {
            let mode = if read_only { " (read-only)" } else { "" };
            format!("Tasklode: {url}{mode}")
        };
        writeln!(out, "{line}")?;
        if board.is_some() && !json {
            writeln!(out, "{}", setup::NEXT_STEPS)?;
            writeln!(out, "Undo setup: tasklode setup --undo")?;
        }
        out.flush()?;
        if open && let Err(error) = open_browser(&url) {
            eprintln!("Could not open the browser: {error}");
        }
        Ok(())
    })
    .await
}

fn open_browser(url: &str) -> io::Result<()> {
    use std::process::{Command, Stdio};

    let opener = if cfg!(target_os = "windows") {
        let windows = std::env::var_os("SystemRoot")
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "SystemRoot is not set"))?;
        PathBuf::from(windows).join("explorer.exe")
    } else if cfg!(target_os = "macos") {
        PathBuf::from("/usr/bin/open")
    } else {
        PathBuf::from("xdg-open")
    };
    let mut child = Command::new(opener)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

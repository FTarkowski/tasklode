<div align="center">

<img src="docs/assets/logo.svg" alt="" width="96" height="96">

# Tasklode

**A shared task board for people and AI agents.<br>Every task is a Markdown file in your git repository.**

[![CI](https://github.com/FTarkowski/tasklode/actions/workflows/ci.yml/badge.svg)](https://github.com/FTarkowski/tasklode/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

### [▶ Try the live demo](https://ftarkowski.github.io/tasklode/)

Runs in your browser, no install. Changes stay on your device.

[Install](#install) · [Benchmark](docs/benchmark.md) · [Task format](docs/task-format.md) · [CLI](docs/cli.md) · [Agents](docs/agents.md) · [Roadmap](docs/roadmap.md)

<img src="docs/assets/agent-and-person.gif" alt="An agent asks tasklode next for work, moves the task, shows the Markdown file behind it, and the board updates live; then a person drags a card to Done" width="100%">

</div>

> **Status:** early releases (0.0.x). The board, the CLI, the setup wizard, the background service and task links work today. Next up: git sync from the board and an MCP server. See the [roadmap](docs/roadmap.md).

## Why

A growing `TODO.md` can be hard to scan, and concurrent edits to nearby lines can cause Git conflicts.

Tasklode keeps one Markdown file per task, next to your code, and puts a live board and a CLI on top of the same files. People drag cards in the browser; agents run `tasklode next`, read one task and move it when done. Git keeps the history of who changed what.

In real agent sessions on 200 tasks (find the top task, read it, mark it in progress, then done), the agent used about 45% fewer input tokens with the Tasklode CLI than with a single TODO.md. When several agents add tasks on separate branches, a single TODO.md produced merge conflicts (7 of 8 merges with eight agents); Tasklode produced none and repaired the duplicate IDs automatically. Method, raw numbers and limits: [benchmark](docs/benchmark.md).

```mermaid
flowchart TB
    people["People<br/>board in the browser"] --> server["tasklode serve<br/>local web server"]
    agents["AI agents<br/>tasklode CLI · JSON"] --> core
    server --> core["Tasklode core<br/>validation · safe line edits"]
    core --> files["Task files (.md)<br/>in your git repository"]
    editor["Any editor · git pull"] --> files
    files -. live reload .-> server
```

## Features

- **Plain files.** One `.md` file per task with YAML frontmatter. Readable and editable in any editor; no database, nothing hidden.
- **Writes that keep your text.** Changing a field rewrites only that line; comments, key order and unknown fields stay. Writes are atomic and refuse to overwrite a file that changed on disk.
- **A board for people.** Drag and drop, a Board with View and per-column sorting, a sortable Table, a filter (`assignee:@anna priority:high`), a task editor with Markdown, live reload when files change outside the browser.
- **Linked tasks.** Set prerequisites and suggest next steps. Follow links from the task editor or show numbered arrows on the Board. The CLI queue skips tasks waiting for prerequisites by default.
- **A CLI for agents.** `--json` and `--fields` for compact output, `next` for the next task to take, `--as @agent` to record who changed it, clear exit codes. A ready-made [skill](docs/skills/tasklode/SKILL.md) tells an agent how to work with the board.
- **Git built in.** The Git panel shows and commits changes in the current board’s repository, including nested repositories. Each person's settings are a file in the repository, so they follow you to every machine.
- **Yours to shape.** Columns, priorities, areas, members (people and agents) and the ID prefix are edited in the UI or in `config.yml`.
- **One binary.** Written in Rust, with the web UI built in. Runs locally on `127.0.0.1` with a strict Content Security Policy.

## Privacy and network access

Tasklode sends **no telemetry, usage statistics or crash reports**. The installed board works offline and never checks for updates in the background.

- The installers and [`tasklode self-update`](docs/cli.md#update-tasklode) contact GitHub Releases when you run them. This includes `self-update --check`.
- **Settings → Appearance → Show member avatars** is off by default. When enabled in your saved preferences, the browser automatically requests images from GitHub using members’ GitHub usernames.
- Opening a documentation, profile or task link takes you to its destination. The board skips images in task Markdown.

See [Network access](docs/architecture.md#network-access) for request details and how to check saved preferences.

## Screenshots

**Table view**

<img src="docs/assets/table.png" alt="Table view with number, title, area, status, priority, assignees, tags and due columns" width="100%">

**Task editor**

<img src="docs/assets/task-editor.png" alt="Task editor with body, notes, status, area, priority, assignees, tags and due date" width="70%">

**People and agents as members**

<img src="docs/assets/members.png" alt="Settings window listing people and agents as members" width="80%">

## A task on disk

```markdown
---
type: task
id: TL-12
title: Password reset by email
task_status: in-progress
assignees: ["@anna", "@coder-bot"]
priority: high
tags: [auth]
due: 2026-12-18
created: 2026-12-05
---
## Description

Send a one-time link that expires after 30 minutes.

## Notes
- 2026-12-09 @coder-bot: email template done, token storage next.
```

## Getting started

### Install

**Linux (x86-64) and macOS (Intel and Apple silicon)**

```sh
curl -fsSL https://raw.githubusercontent.com/FTarkowski/tasklode/main/install.sh | sh
```

**Windows (x86-64, PowerShell 5.1 or later)**

```powershell
irm https://raw.githubusercontent.com/FTarkowski/tasklode/main/install.ps1 | iex
```

**Update** with `tasklode self-update`. The installers and updater include pre-releases. Set `TASKLODE_VERSION` to a release tag, such as `v0.0.4`, to pin an installation.

### Open your board

```sh
cd your-repo && tasklode
```

On the first run, choose task lists, an existing Tasklode folder, a folder of Markdown notes, or an empty board. The wizard previews what it will create and offers to mark imported lists as migrated. Existing Tasklode folders can be used in place. Later runs open the board at `http://tasklode.localhost:4280/`. Use `tasklode --no-open` to print the URL and start the server without launching a browser.

See the [CLI guide](docs/cli.md#first-run) for setup and undo, or the [agent installation guide](docs/agent-install.md) for unattended installation and setup.

### Run in the background

Run `tasklode service install` from a configured repository to add it and start Tasklode in the background at login. The login service runs under your account and serves the [registered repositories](docs/cli.md#background-service) from one process. Add another configured repository with `tasklode service add /path/to/your-repo`.

Open [tasklode.localhost:4280](http://tasklode.localhost:4280/) and choose a repository from the project name in the header. Each repository also has a direct address, such as `http://your-repo.tasklode.localhost:4280/`. Run `tasklode service status` for addresses and the log path.

The installers offer to enable the service in an interactive terminal. Set `TASKLODE_AUTOSTART=1` to opt in when scripting an installation.

### Download a binary manually

Choose the archive for your system from [Releases](https://github.com/FTarkowski/tasklode/releases), extract it, and put `tasklode` (or `tasklode.exe`) on your PATH. Binaries are available for Linux and Windows on x86-64, and macOS on Intel and Apple silicon. Each release with binaries includes a `SHA256SUMS` file for checking the downloads.

### Build from source

Rust and Node.js are required:

```bash
git clone https://github.com/FTarkowski/tasklode && cd tasklode
(cd web && npm ci && npm run build)
cargo install --path crates/tasklode-cli
```

## Uninstall

Run `tasklode service uninstall` first if you enabled start at login.

- **Linux and macOS** — run `rm ~/.local/bin/tasklode`. If you installed with `TASKLODE_INSTALL_DIR`, remove the binary from that directory.
- **Windows** — remove `%LOCALAPPDATA%\Programs\tasklode` (or your `TASKLODE_INSTALL_DIR`) and remove that directory's entry from your user `Path` in Environment Variables.

Your board and task files remain in the repository.

## Command line

Run `tasklode help` to browse commands or `tasklode help agents` for the agent workflow. Use `tasklode board list` to see which boards are configured and how many tasks are open. The [CLI reference](docs/cli.md) covers adding, renaming, moving, removing and selecting the default board.

## Working with agents

Add one line to your project's `AGENTS.md` or `CLAUDE.md`:

```markdown
Use the `tasklode` CLI to read and change tasks on the boards defined in `.tasklode/config.yml`.
```

A typical agent session:

```bash
tasklode next --claim --as @coder-bot --json
tasklode show TL-7 --body-only
tasklode handoff TL-7 --as @coder-bot --done "Updated the parser" \
  --checked "cargo test" --status review
```

More in [docs/agents.md](docs/agents.md).


Use the [task-list migration skill](docs/skills/tasklode-migrate/SKILL.md) to bring an existing checklist, todo.txt, tracker export, or set of notes into Tasklode.

## Limitations

- `--as` records who claims responsibility for a change. It provides no authentication.
- Clones see each other's changes only through Git. After a merge, Tasklode repairs duplicate IDs automatically. Git conflicts where both clones changed the same path still need resolution. Links to the shared ID follow the task that keeps it.
- Claim prevents two agents from taking the same task within one working copy. Separate clones can still claim the same task independently.

## Where it runs

Today Tasklode runs on your machine and works on the files in your working copy; git carries the changes to everyone else. A server mode (a shared instance in a container, with sign-in in front of it) is planned for a later version — see the [roadmap](docs/roadmap.md).

## Documentation

- [Vision](docs/vision.md) — problem, principles, non-goals
- [Task file format](docs/task-format.md) — the contract between Tasklode and your files
- [Command line](docs/cli.md) — commands, JSON output, exit codes
- [Agent workflow](docs/agents.md) and [skill](docs/skills/tasklode/SKILL.md)
- [User interface](docs/ui.md) — design and themes
- [Architecture](docs/architecture.md) — components, data flow, security
- [Roadmap](docs/roadmap.md) · [Decision records](docs/decisions/)
- [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Code of conduct](CODE_OF_CONDUCT.md)

## How it is built

Tasklode is developed by its maintainer together with AI coding agents — Claude Code and Codex — working the way Tasklode is meant to be used: people decide and review, agents implement and test, and every change goes through review and CI before it is merged.

## License

[MIT](LICENSE)

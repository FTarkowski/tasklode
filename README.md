# Tasklode

**Git-native kanban for humans and AI agents.** Tasks are Markdown files in your repository, the board is a visual editor for them, and git is the database and the audit log.

> **Status: early development.** Nothing here is usable yet. This README describes where the project is going, not what already works.

## Why

AI agents read and write Markdown and git better than any ticket-system API. Humans still want a board: columns, drag and drop, who is doing what. Most tools make you choose — either tasks live in files (great for agents, hard to see) or in a database behind a web app (nice board, a second source of truth).

Tasklode keeps the files as the only source of truth and puts a live, interactive board on top of them.

## Planned ideas

- **One Markdown file per task**, with YAML frontmatter (compatible with [OKF](https://github.com/GoogleCloudPlatform/open-knowledge-format)-style notes and Obsidian). Readable by people, editors and agents alike.
- **Interactive board = file editor.** Dragging a card, editing a title or assigning `@someone` writes the file immediately; editing the file outside the board updates the board live.
- **Git as the database.** History, authorship (human or agent), revert and review come from git. Background fetch shows remote changes; writes are applied as operations on top of the latest state, not as blind text merges.
- **Guardrails for agents, enforced by the tool, not the prompt.** For example: an agent cannot move a card to `done` without a proof of work; some areas can only be closed by a human.
- **Interfaces for agents:** CLI and an MCP server; later an optional self-hosted server mode.

## How is it different?

Several Markdown task managers and agent-friendly kanban boards exist. Tasklode's bet is narrower:

1. **It adapts to your existing Markdown notes** instead of imposing its own layout.
2. **Git is the database and the audit log**, with operation-based writes for safe concurrent work.
3. **Rules for agents are enforced by the tool**, bound to who performs the action.

## Known limitations

- Rules can only be fully enforced when agents use Tasklode's interfaces; anyone with write access to the files can still edit them (git keeps the history).
- Sync is near-real-time through git, not live collaborative editing.
- Self-hosted only; no hosted service.

## Repository layout (planned)

```
.tasklode/
  config.yml     # columns, tags, priorities, rules, git settings
  users.yml      # humans and agents taking part
  boards/
    <board>/
      TL-1-some-task.md
```

## Documentation

- [Vision](docs/vision.md) — problem, principles, users, strengths, non-goals
- [Task file format v0.1](docs/task-format.md) — the contract between Tasklode and your files
- [Architecture](docs/architecture.md) — components, data flow, git sync, security model
- [Command line](docs/cli.md) — commands and JSON output
- [Agent workflow](docs/agents.md) and [reusable skill](docs/skills/tasklode/SKILL.md)
- [User interface](docs/ui.md) — design principles and themes
- [Roadmap](docs/roadmap.md) — MVP, v1, v2 and exit criteria
- [Decision records](docs/decisions/)
- [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

## License

[MIT](LICENSE)

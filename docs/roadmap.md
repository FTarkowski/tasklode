# Roadmap

> Status: draft. Versions are scopes, not dates.

## Milestone 0 — Foundations (before code)

- [x] Task file format v0.1 agreed ([task-format.md](task-format.md))
- [x] Rust workspace + React app skeleton, CI (build, `cargo clippy`, `cargo test`, frontend lint/tests)
- [x] Round-trip test corpus: tricky frontmatter (comments, key order, unknown fields, multiline strings), bodies with code blocks

**Exit criteria:** parsing then writing any file from the corpus without edits produces identical bytes.

## MVP — interactive board on local files

- [x] `tasklode serve` — opens the board for the current repository on `localhost`
- [x] Board view: columns from `config.yml`, cards with title, assignees, priority, tags, due date
- [x] Table view: sortable list of the same board, with Board and Table tabs
- [x] View options for visible board and table fields and table sorting
- [x] Drag and drop between columns and within a column (`rank`) → file written immediately
- [x] Edit lock: padlock in the top bar (per member or browser) and `tasklode serve --read-only`
- [x] Card panel: linkable details, title, status, tags, priority, assignees (from `users.yml`), due date, and plain-text Markdown body editing
- [x] Render Markdown in the card panel
- [x] Append-only notes in the card panel and CLI
- [x] Create and archive tasks (`+` in a column, "Archive" on a card, "Archive all" in the column menu)
- [x] Browse and restore archived tasks from the board or CLI
- [x] Archive tasks automatically a set number of days after they enter a column
- [x] Card actions for opening files, copying links and paths, moving cards, and archiving tasks
- [x] Copy and paste board tasks with keyboard shortcuts and numbered copy titles
- [x] Optional task areas, managed in Settings, visible on cards and selectable in task forms
- [x] Reject duplicate titles when renaming a task within its column
- [x] Column menu: edit details, work-in-progress limit, hide from view, delete when empty, move left/right; add column
- [x] Filter bar: keywords and fields (`tag:`, `assignee:`, `priority:`, `status:`, `due:`), negation, kept in the URL
- [x] Live reload: external edits appear without refresh; invalid files shown with a diagnostic, read-only; tasks in a removed column can be moved to an existing one
- [x] Card edits refuse to overwrite a newer version and offer reload
- [x] [CLI](cli.md) for people and agents with `list`, `show`, `new`, `move`, `edit`, `archive`, `restore` and `validate`
- [x] Git **status** panel: branch, upstream behind/ahead, and uncommitted board and settings files in their own repositories; manual **Commit** button
- [x] Local security: localhost bind, `Host`/`Origin` checks, sanitised Markdown, and Content Security Policy
- [x] Align board cards and column headers, add responsive editor motion and overlay dropdowns
- [x] Compact, minimal UI with themes Tasklode (default) and GitHub, each dark and light ([ui.md](ui.md))
- [x] Outlined and Elevated interface styles, combinable with every theme
- [x] Switch boards smoothly, with browser history for each board
- [x] Settings window with Profile, Appearance, Members, Board, Git and About
- [x] Repository-backed member preferences and task attribution, with browser fallback
- [x] Board settings for ordered priorities, colors and the task ID prefix
- [x] Per-board areas, columns, priorities and agent queue, with repository defaults
- [x] CLI priority commands and field projection for `next`

**Exit criteria:** daily use on one real board for 2 weeks without data loss; round-trip corpus green; no file changed except the edited fields.

## Next — work on your existing files in place (top priority)

Point Tasklode at the folder where your task notes already live (for example `docs/todo`) and work on those files where they are: nothing is copied or moved.

- [x] `tasklode init [--board <folder>] [--prefix <prefix>]` sets up a board for an existing folder
- [x] Notes without `type: task` in a board folder are skipped quietly
- [x] Board folders must stay inside the repository (no `..`, no absolute paths)
- [x] Settings → Board → Boards: add a board, choose its folder, rename the ID, and remove a board while keeping its files
- [x] `tasklode adopt <folder> [--dry-run]` adds missing task fields to existing notes with line edits only
- [x] Document the in-place file rule, setup with `init`, and how agents can adopt a repository
- [x] Map task fields to existing frontmatter keys and show the mapping in Board settings
- [x] Import Markdown checklists, CSV and todo.txt with a dry run and per-item diagnostics
- [x] Claim tasks in one working copy and hand off work for review from the CLI
- [x] Show the handoff in the task editor and on cards in review columns

## v1 — git sync and agents

- [ ] Operation queue (move, edit, assign, note) used by every interface
- [ ] Batched auto-commit with readable messages and correct author (human or agent)
- [ ] Background fetch, fast-forward-only pull when clean, banner otherwise
- [ ] Push modes `off | commit | auto`; re-apply operations after a rejected push
- [ ] CLI: `assign`
- [ ] MCP server (stdio) with the same operations and validation
- [ ] Rules engine: allowed transitions, required sections (proof of work), human-only actions
- [ ] Card history from git (who changed what, when)
- [ ] Roadmap view (needs start dates)
- [ ] Scheduled tasks: a start date and time before which a task is not offered by `next`, and timed moves set per task in an "Advanced" section (for example: move to In progress at a given time, or back from Review to In progress if not approved by a deadline), editable by people and agents

**Exit criteria:** two clones and one agent working on the same board for a week; no lost or duplicated changes; every change attributable.

## v2 — self-hosted server for teams and agent fleets

- [ ] Server mode: container, dedicated git clone, single writer process, push to remote
- [ ] Authentication via reverse proxy (forward-auth/OIDC) and per-agent API/MCP tokens (scopes, expiry, revocation)
- [ ] MCP over HTTP, REST API
- [ ] Webhooks from GitHub/GitLab instead of polling
- [ ] Multiple repositories, combined views
- [ ] Events for agents (a card entering a column wakes the assigned agent)

## Later / ideas

- Interactive demo in the browser: the web UI with a simulated backend, each visitor gets their own board

- UI translations (language switcher)
- View options: alternative board column grouping, swimlanes, table grouping, multi-field sorting, numeric column totals, quick filters by field values, and saved named views
- Import from GitHub Issues, Backlog.md and YAML
- Timeline / roadmap view, weekly report generation
- Dependencies graph (`blocked_by`), critical path
- Desktop app (Tauri) using the same core
- Plugins for custom fields and rules
- Obsidian plugin that shows the same board
- Theme editor: adjust a theme or create your own (dark and light)
- Board-level lock in `config.yml` (`locked: true`) that blocks changes for everyone, CLI and agents included — to consider together with the v1 rules engine

## Development paths (choices to revisit)

| Path | When it makes sense |
|---|---|
| Stay local-first only | if solo/small-team use dominates |
| Invest in server mode | if agent fleets sharing one board is the main use |
| Become an "adapter" over existing vaults | if the strongest pull is from Obsidian/OKF users |

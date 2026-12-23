# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.0.18] — Rules engine and scheduled tasks

### Added

- Set a start date or time for `next` and `next --claim`. Schedule column changes from the CLI or the card’s Advanced section, optionally conditional on the current column. Writable servers catch up on missed deadlines and report moves refused by workflow rules.
- Configure allowed moves, required Markdown sections and human-only destinations in `config.yml`, with per-board overrides. Set `locked: true` to make a board read-only in the CLI and web app. CLI JSON errors distinguish `rule` and `locked` refusals.

## [0.0.17] — Import from GitHub Issues and Backlog.md

### Added

- Import local GitHub Issues JSON exports and Backlog.md task folders from the CLI or when adding a board. Preview tasks and warnings without changing the source.
- Document how to write an import adapter or convert another task list to CSV or YAML.

### Fixed

- In the Elevated style, the board picker text no longer runs into its arrow and column header buttons keep their icon size.
- Hovering buttons, selects and cards only tints their background, so outlines no longer pop in, and the board picker uses the same styled list as other selects.

## [0.0.16] — Faster reads, agent-friendly CLI, service restart on update

### Added

- CLI errors with `--json` include a stable reason code on stderr so scripts can distinguish an empty queue from a failed request.
- `tasklode help agents` explains how to handle untrusted task content and use the version from `show` for a conditional edit.

### Changed

- `tasklode self-update` restarts the running login service and checks its version after installation. Use `--no-restart` to skip the restart.
- Speed up task reads and automatic archiving, and share live reload scans across clients of the same repository.

### Fixed

- `tasklode setup --undo` no longer fails on a brief manifest lock immediately after an import.
- `next --claim` skips tasks already assigned in progress and can claim the next available task in the same column.
- `tasklode version --json` returns the installed version as a JSON object.

## [0.0.15] — Safer writes and commits, interface polish

### Changed

- Ask browsers to skip DNS prefetching for links on the local board and document network access for avatars, installation and updates.
- Buttons and cards no longer move up on hover, in both interface styles.
- Scroll a long list of notes inside the task window instead of stretching it, starting at the newest note.
- Say in the delete dialog how many tasks keep a column from being deleted, instead of trying and failing.

### Fixed

- Ask before closing a task, or opening a linked one, while a typed note has not been added.
- Keep Fit to screen column widths while switching boards.
- In the Elevated style, keep Filter syntax a plain link, keep the selected view tab filled on hover, and give select lists rounded, accent-highlighted options in browsers that support styling them.
- Retry for about a minute when a restored tab loads before the service is ready, instead of showing that the repository is no longer registered.
- Commit only the files shown in the Git preview, ask for a fresh review when the list changed, let non-task files be left out when the board folder is the repository root, refuse partially staged files, and never commit temporary or lock files.
- Prevent concurrent task creation, copying and imports in the same working copy from assigning the same task ID.
- Refuse column edits that would drop unknown keys from a status in `config.yml`, naming the key instead.
- Keep copied tasks out of auto-archive until their own time in the column passes, skip tasks with an invalid `status_since` and report it in `validate`, and leave a task for the next check when its file changed after the scan.
- Refuse to read or write repository metadata through symbolic links, including a linked `.tasklode/` directory.
- Keep symbolic links to tasks intact when adding notes, archiving, restoring or moving cards. Changes go to the target file inside the repository.
- Align `tasklode list` columns and shorten titles without splitting emoji, wide characters or letters with combining marks.

## [0.0.14] — Auto-archive, Elevated style, per-board settings

### Added

- Choose an Elevated interface style with soft shadows, rounded surfaces and pill buttons, combinable with every theme and color mode.
- Archive tasks automatically a chosen number of days after they enter a column, including days when Tasklode was not running.
- Set `TASKLODE_BOARD` to keep CLI task lookups and creation on the working board, with an explicit `--board` override.
- Customize areas, columns, priorities, and the agent queue per board, with repository defaults for settings a board inherits.

### Changed

- Switch boards without a blank loading state, with a short fade and a browser history entry for each board.
- Include the board and title in CLI task write confirmations and document how agents should verify task IDs before writing.
- Show the repository folder name by default and let users set a project name in Board settings or from the CLI.

### Fixed

- Let tasks left in a removed column be moved to an existing column from the CLI or the board diagnostics.
- Keep personal board preferences when a board ID is renamed.
- Keep form controls closed when clicking empty space in settings, task editors, and dialogs.

## [0.0.13] — Git panel per repository, smarter filter, friendlier CLI

### Added

- Filter Board and Table by exact task IDs, ID ranges, or lists of IDs and ranges.
- Show the installed version, background service, and repository boards with `tasklode status` or `tasklode --status`.
- Add familiar CLI help and version forms and suggest corrections for mistyped commands.

### Changed

- Show agents how to write structured Markdown task bodies and fill in fields from known context when creating or migrating tasks.

### Fixed

- Store board folders with `/` in configuration and setup records, and load older Windows-style board paths on every platform.
- Recover task saves blocked by stale temporary files and list those files as warnings in `tasklode validate`.
- Show how to remove unavailable repositories in the web board and CLI, and explain how to clear the list after uninstalling the background service.
- Find task IDs on any configured board in the CLI and report duplicate IDs before editing.
- Show and commit board changes in the correct Git repository, including nested repositories, while keeping setup undo manifests local.

## [0.0.12] — board commands, grouped help, simpler setup

### Added

- List, rename, move, remove, and select the default board from the command line.
- Group CLI help by job and add an agent workflow guide at `tasklode help agents`.

### Changed

- Use numbered setup choices and a single editable plan showing boards, migration, members, areas, and shortened titles.
- Suggest sibling lists alongside an existing task folder and show already imported sources separately.
- Warn when Git ignores setup settings or when a task uses an area missing from the configuration.
- Show command groups before global options in CLI help.

### Fixed

- Suggest all sibling task lists with the base list first, simplify setup output, and suppress the dirty-tree warning before the first commit.
- Preserve existing task areas in board configuration when adopting a task folder.
- Store board folder paths from web settings with `/` separators.

## [0.0.11] — setup finds nested repositories

### Changed

- Configure an existing task folder and import task lists together in one undoable setup run.

### Fixed

- Discover task folders and lists in nested Git repositories beneath ignored directories.

## [0.0.10] — several task files, board switcher, migration header

### Added

- Show open task counts in the board switcher.
- Preview and import task lists as new boards from Board settings.
- Select sibling task lists during setup and import them into one board with areas or into separate boards.
- Append boards with `setup --add` or `board add`, and undo the latest addition independently.
- Offer to configure existing Tasklode folders in place and to mark imported lists with an undoable migration header.
- Document unattended installation and setup for agents, including `TASKLODE_INSTALL_DIR` on Windows.

### Changed

- Name wizard boards and folders from their sources and default empty wizard boards to `todo`.

### Fixed

- Skip unavailable repositories in the background service and show their warnings in service status and the web UI.
- Warn when installing the background service outside a configured repository.
- Store board folders with `/` separators on Windows so the configuration works on every system.

## [0.0.9] — daily-use fixes: card dates, column widths, setup

### Added

- Offer an optional people and agents step in setup and show registration commands for unknown CLI authors.
- Set explicit queue and handoff defaults during setup when the board has a review column.
- Show creation dates on Board cards and offer Short, Day/month, and Month/day date formats for creation and due dates.
- Fit Board columns to the screen, set a shared width, or reset widths from Board View options.
- Resize Board columns with the pointer or keyboard and remember widths per board.

### Changed

- Preserve unmapped YAML and CSV import values in a Markdown comment visible in the raw editor.
- Update agent guidance to use the board’s agreed priorities and allow direct editing of task body text.

### Fixed

- Give columns default colors when setup creates a new board configuration.
- Show focus outlines only during keyboard navigation, not after clicks, dragging a column edge or pressing Super, Shift or shortcuts.
- Scope Ctrl+A and Cmd+A to the clicked Markdown body or Notes preview in the task editor.

## [0.0.8] — duplicate ID repair, browser demo, benchmark

### Added
- Try Tasklode in a browser demo that saves changes on your device.
- Add the Tasklode logo as the web UI favicon.
- Add reproducible benchmarks: estimated tokens, real agent sessions and Git merges, comparing a single TODO.md with Tasklode.

### Fixed
- Repair duplicate task IDs automatically after a merge, with a board notification and a `tasklode renumber --dry-run --json` preview.

## [0.0.7] — sorting, background service, task links

### Added
- Sort Board cards through View or a column’s menu, with personal settings for each board.
- Serve several registered repositories from one local process with `tasklode serve --all`, with a remembered repository switcher and direct addresses.
- Manage start at login with `tasklode service install`, `uninstall`, and `status` on Linux, macOS, and Windows. Installers offer to enable it in an interactive terminal.
- Link tasks with hard prerequisites and suggested next steps, with reverse links, Board arrows, and readiness marks in the web UI.
- Add `tasklode link` and `tasklode unlink`, including insertion between a prerequisite and its dependent. Validate links from the CLI and the Board diagnostics panel.
- Skip blocked tasks in `next` and refuse to claim blocked tasks by default. Change this in **Settings → Board → Agent queue**.

### Changed

- Make Board links easier to follow with outlined arrowheads, source priority colors, and numbered right-angle routes that use separate lanes in gutters and pass between cards.
- Local board URLs use `tasklode.localhost`. The server binds to loopback and checks the request host and write origin.

## [0.0.6] — setup wizard

### Added
- Open an existing board with `tasklode`, or use the first-run wizard to preview, import, serve, and undo a new board while preserving the original files.
- Import YAML task lists and register areas found in YAML and CSV sources automatically.
- Recognize checkboxes in ordered and unordered Markdown lists.
- Document uninstallation and print removal instructions after installing.

### Fixed
- Keep long and multiline imported titles in the task body and use shorter titles on cards.
- Report import issues with line numbers and compact diagnostics.

## [0.0.5] — one-command install

### Added
- Install release binaries with one command on Linux, macOS, and Windows.
- Check for and install releases from the CLI with `tasklode self-update`.
- Link optional GitHub and GitLab usernames to members in Settings or from the CLI.
- Preview and import local Git authors with per-address email controls in Settings and the CLI.
- Opt in to GitHub avatars and GitLab initials on Board cards, in Table, and in Members.

### Fixed
- Double-clicking a card no longer selects text on the Board; copy from the task editor instead.

## [0.0.4] — customization

### Added
- Choose single-click or double-click to open tasks, toggle keyboard shortcuts, and set how external changes appear on Board cards in **Settings → Appearance**.
- Choose and reorder card fields and Table columns, hide the Table ID column, and switch between short and full task IDs in **View**.
- Remember each board's Table sort in personal preferences and save valid sort overrides from shared links.
- Choose a home board in **Settings → Profile**. Set `default_board` in `config.yml` to choose the CLI default, shown in **Settings → Board → Boards**.
- Set the search order for `next` and `next --claim` and the target column for `handoff` in **Settings → Board → Agent queue** or `config.yml`.

## [0.0.3] — downloadable binaries

### Added
- Show the project and current board in the toolbar and the project name in the browser tab.
- Release archives for Linux, Windows, and macOS with SHA-256 checksums.

### Fixed
- Git status and quick commits include every configured board folder alongside `.tasklode/`.

## [0.0.2] — work on existing notes

### Added
- Configure frontmatter keys for adopted task notes and see the effective mapping in **Settings → Board**.
- Import Markdown checklists, CSV and todo.txt with a dry run, duplicate detection and an itemized report.
- Claim tasks in one working copy with `claim` or `next --claim`.
- Use `handoff` to save a review summary and move a task together. The task editor highlights that summary and cards in review show a badge.
- `tasklode init` sets up a board in a new or existing notes folder, with options for the board folder and task ID prefix.
- `tasklode adopt` previews and adds missing task fields to Markdown files in place, preserving their paths and content.
- **Settings → Board → Boards** lists board folders and task counts, and lets you add, rename, and remove boards while keeping their files.
- Customize each priority's color and animation in **Settings → Board → Priorities**, in `config.yml`, or through the CLI.
- Change an existing board's folder in **Settings → Board → Boards** while keeping its files in place.
- Set or clear a task's area and a member's email from the CLI.
- Use `tasklode config` to change the task ID prefix or the columns skipped by `next`.
- Resize Table columns with a pointer or keyboard, fit them to visible tasks, and save widths in personal preferences.
- Cards briefly highlight after an external file change and show who changed them, when known, for about a minute.
- A task-list migration skill for importing checklists, todo.txt, tracker exports, and notes with a reviewed dry run.

### Changed
- The toolbar Git button previews changed board files and opens a quick commit form with a link to Git settings.
- Suggested Git commit messages use the task ID from frontmatter, including for adopted files.
- Board scans skip ordinary Markdown notes. Broken files declared as tasks still appear in diagnostics.
- Board folders must be inside the repository. Absolute paths and paths with `..` are rejected.
- Every priority uses a triangle. Critical is red, high is yellow, medium is blue, and low is gray. By default, only critical and high animate.
- Restore a priority's default animation in Settings or with `tasklode priority rename NAME NAME --clear-animation`.

## [0.0.1] — first preview

### Added
- Task file format v0.1: one Markdown file per task with YAML frontmatter; line-based edits that keep comments, key order and unknown fields.
- Board in the browser: drag and drop, Board and Table views, filter, task editor with Markdown and notes, archive and restore, live reload.
- Settings: profile, appearance, members (people and agents), board columns, priorities, areas and ID prefix; per-person preferences stored in the repository.
- Git panel: status of board files and commits limited to `.tasklode/`.
- CLI for people and agents: `list`, `show`, `new`, `move`, `edit`, `note`, `next`, `archive`, `restore`, `validate`, `user`, `priority`, `serve`; `--json`, `--fields`, `--as`.
- Agent workflow guide and a reusable skill.

[Unreleased]: https://github.com/FTarkowski/tasklode/compare/v0.0.18...HEAD
[0.0.18]: https://github.com/FTarkowski/tasklode/compare/v0.0.17...v0.0.18
[0.0.17]: https://github.com/FTarkowski/tasklode/compare/v0.0.16...v0.0.17
[0.0.16]: https://github.com/FTarkowski/tasklode/compare/v0.0.15...v0.0.16
[0.0.15]: https://github.com/FTarkowski/tasklode/compare/v0.0.14...v0.0.15
[0.0.14]: https://github.com/FTarkowski/tasklode/compare/v0.0.13...v0.0.14
[0.0.13]: https://github.com/FTarkowski/tasklode/compare/v0.0.12...v0.0.13
[0.0.12]: https://github.com/FTarkowski/tasklode/compare/v0.0.11...v0.0.12
[0.0.11]: https://github.com/FTarkowski/tasklode/compare/v0.0.10...v0.0.11
[0.0.10]: https://github.com/FTarkowski/tasklode/compare/v0.0.9...v0.0.10
[0.0.9]: https://github.com/FTarkowski/tasklode/compare/v0.0.8...v0.0.9
[0.0.8]: https://github.com/FTarkowski/tasklode/compare/v0.0.7...v0.0.8
[0.0.7]: https://github.com/FTarkowski/tasklode/compare/v0.0.6...v0.0.7
[0.0.6]: https://github.com/FTarkowski/tasklode/compare/v0.0.5...v0.0.6
[0.0.5]: https://github.com/FTarkowski/tasklode/compare/v0.0.4...v0.0.5
[0.0.4]: https://github.com/FTarkowski/tasklode/compare/v0.0.3...v0.0.4
[0.0.3]: https://github.com/FTarkowski/tasklode/compare/v0.0.2...v0.0.3
[0.0.2]: https://github.com/FTarkowski/tasklode/compare/v0.0.1...v0.0.2
[0.0.1]: https://github.com/FTarkowski/tasklode/releases/tag/v0.0.1

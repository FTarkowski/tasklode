# Tasklode CLI

Run `tasklode` from your repository root to open the board or start the setup wizard. Run other board commands in a Tasklode repository or pass `--root`. The CLI reads and writes the same Markdown files as the local web board. `self-update`, `service`, and `serve --all` can run from any directory.

## Global options

| Option | Default and behavior |
|---|---|
| `--root <dir>` | Walk up from the current directory and use the first directory containing `.tasklode/`. `init`, `setup`, and bare `tasklode` default to the current directory. |
| `--board <id>` | Select a board explicitly, overriding `TASKLODE_BOARD`. With `init`, pass a folder instead. `adopt` selects its board by the folder argument. `validate` and `serve` use all boards. |
| `--no-open` | Skip launching a browser with bare `tasklode`, `setup`, or `serve --all`. |
| `--json` | Print one JSON value to stdout. Diagnostics go to stderr. |
| `--as @user` | Attribute a writing command to an ID from `users.yml`. When a task changes, the CLI records `updated_by` alongside `updated`. It also uses the ID as the note author. |

Global options may appear before or after a command.

Set `TASKLODE_BOARD` to a board ID to scope task ID lookups and select the board for `new`, `import`, `list`, and `next` (including `next --claim`). With neither the variable nor `--board`, task ID commands search all boards. The other commands use `default_board` from `config.yml` or the first listed board if the configured default is missing.

## Help and version

- Use `tasklode help`, `tasklode --help`, or `tasklode -h` for the grouped overview.
- Use `tasklode help <command>` or `tasklode <command> --help` (also `-h`) for command help. For nested commands, use `tasklode help board add` or `tasklode board add --help`.
- Commands without positional arguments also accept `help` after the command, as in `tasklode board help` or `tasklode user help`. Use `tasklode help agents` for the agent workflow.
- Use `tasklode version`, `tasklode --version`, `tasklode -V`, or `tasklode -v` to print the installed version.

## Task ID arguments

Use `show`, `edit`, `schedule`, `move`, `note`, `archive`, `restore`, `claim`, `handoff`, `link`, and `unlink` with a task ID from any configured board. If the task is outside the board selected by `TASKLODE_BOARD` or `--board`, the error names its board and shows which explicit `--board` flag to pass. Duplicate IDs are rejected, with the boards listed and a hint to run `tasklode renumber`.

These commands accept `3`, `'#3'`, or the full ID `TL-3` with a case-insensitive prefix. Quote `'#3'` in the shell. Unknown IDs and ambiguous short IDs give `error: no task` with the supplied argument. Output uses the full ID stored in the file. The `move --before` task must be on the same board as the task being moved. Link targets in `--blocked-by`, `--next`, `--after`, and `--before` use exact full IDs and can refer to tasks on other boards, including when `--board` selects the link owner’s board. With `TASKLODE_BOARD` set, an insertion with `--after` and `--before` requires both edited tasks (the inserted task and its successor) to be on the selected board. Unset the variable to insert across boards.

The [personal display and interaction preferences](task-format.md#8-preferencesidyml) apply to the web views. CLI input and output use the ID forms above.

## Commands

| Command | Options and behavior |
|---|---|
| `tasklode` | Start the local board server and launch a browser when `.tasklode/config.yml` exists. Start the setup wizard otherwise. |
| `status`, `--status` | Show the version, background service and registered repositories, and this repository’s board URL and open task counts. Discovers the repository from the current directory or `--root`. Outside a Tasklode repository, prints setup guidance and exits successfully. |
| `setup` | Find task sources and configure one or more boards. See [First run](#first-run) for all flags and undo. |
| `board list` | List configured boards in order with their ID, folder and open task count. JSON rows use `id`, `folder` and `open_task_count`. Done and archived tasks are excluded. |
| `board add ID --folder PATH [--import FILE --format F]` | Append one board to an existing configuration. Use a repository-relative folder and an explicit board ID. Optional import formats are `gfm`, `csv`, `yaml`, `todotxt`, `github`, and `backlog-md`. |
| `board rename OLD NEW [--move-folder]` | Change a board ID. With `--move-folder`, rename a folder named after the old ID in the same parent directory. The destination must be free. |
| `board move ID PATH` | Move the folder with a filesystem rename to an unused repository-relative path. Git picks up the changes in the working tree. |
| `board remove ID [--delete-files]` | Remove the board from configuration. Files stay on disk unless `--delete-files` is supplied. This flag deletes the entire folder. At least one board must remain. |
| `board default ID` | Move the board to the front and select it as the default. |
| `init [--board FOLDER] [--prefix PREFIX]` | Run from the repository root or pass `--root`. Create `.tasklode/config.yml` with one board called `main` and an empty `.tasklode/users.yml` if missing. The folder defaults to `.tasklode/boards/main` and is created if needed. Existing notes and tasks stay in place. The prefix defaults to `TL`. An existing config causes exit 2. |
| `adopt FOLDER [--dry-run] [--status S]` | Add missing task fields to Markdown files directly in a configured board folder. Preview the additions per file with `--dry-run`. Set the column for files missing a status with `--status S`. |
| `import FILE --format gfm\|csv\|yaml\|todotxt\|github\|backlog-md [--dry-run] [--status S]` | Create one task per item on the selected board. Use `--dry-run` to preview counts, duplicates and unmapped items. See [Import a list](#import-a-list). |
| `list` | Show active cards in column and rank order. Repeat `--status S` to match any of those statuses. Combine with exact `--assignee @x`, `--tag t` and `--priority p` filters. Use `--archived` to see only archived cards. Use `--fields id,title,status` for just those columns. The table limits titles to the available terminal width, or 60 terminal columns when redirected. |
| `show ID` | Show an active task's fields and plain Markdown body. Use the JSON `version` to make a later edit conditional. `--fields id,title,status` selects specific fields. `--body-only` prints the Markdown body exactly when redirected. |
| `next` | Show one active task. Both `next` and `next --claim` skip tasks with a future or invalid `start`. Search `next.columns` from `config.yml` in order, or search only the first non-done column if the setting is absent. Pass `--status todo review` (or repeat `--status`) to override the list. Columns in `done_statuses` are skipped. Tasks with unfinished prerequisites are also skipped by default. Set `respect_blocked_by: false` in `config.yml` or change it in **Settings → Board → Agent queue**. In the first column with a match, choose by configured priority order, then rank and task number. Unlisted or missing priorities sort after configured values. `--assignee @x` filters by an exact ID. Use `--fields id,title,status` to select output fields as with `show`. With no match, exit 1 (`no_work` in JSON). Add `--claim --as @member` to claim the selected task before returning it. |
| `link ID --blocked-by ID [ID...]` | Add one or more prerequisites in the given order. Use `--next ID [ID...]` to add suggested next steps. |
| `unlink ID --blocked-by ID [ID...]` | Remove the given prerequisites. Use `--next ID [ID...]` to remove suggested next steps. |
| `link ID --after ID --before ID` | Insert an active task into a prerequisite link. The task given by `--before` must be active and have `--after` as a prerequisite. That entry is replaced by the inserted task, which gains `--after` as a prerequisite. A failed second write rolls back the first. |
| `claim ID --as @member` | Assign yourself and move an active task into progress in one version-checked write. Tasks with unfinished prerequisites can be claimed when `respect_blocked_by` is disabled. |
| `handoff ID --as @member [--status S]` | Replace or add the `## Handoff` section and move the task in one version-checked write. Repeat `--done TEXT`, `--checked TEXT`, `--not-checked TEXT`, and `--ask TEXT` for several entries. Every entry must be one non-empty line. |
| `new --title T` | Create a task in the first column by default. Set `--status S`, `--area AREA`, `--priority p`, repeatable `--assignee @x` and `--tag t`, `--due YYYY-MM-DD`, and the Markdown body. Prints the assigned ID and file path. |
| `move ID --status S` | Put a task in column `S`. Choose `--before ID`, `--top`, or `--bottom`. The default is the bottom. If the destination has cards without usable ranks, the core assigns them ranks before moving the task. |
| `schedule ID --at TIME --to COL [--from COL]` | Append a move. Use column IDs. Use `schedule ID --clear` to remove all moves. |
| `edit ID` | Set `--start TIME` (clear with `--no-start`), `--title T`, `--status S`, `--area AREA`, `--priority p`, `--due YYYY-MM-DD`, repeatable `--assignee @x`, or the Markdown body. Use `--no-area`, `--no-priority`, `--no-due`, or `--no-assignees` to clear those fields. Repeat `--remove-tag t` and `--add-tag t` to update tags, applying removals first. Omitted fields are left alone. |
| `note ID TEXT` | Append one line to `## Notes`, creating the section if needed. Quote text with spaces. Use `--as @x` to select the author and attribute the update. `--author @x` selects only the note author. When both are set, they must match. The default is the first human user or `@me` if there is none. Text must have 1–500 characters on one line. The note uses the current UTC date. |
| `archive ID` | Hide one active task by setting `archived: true` in its existing file. |
| `restore ID` | Remove the archive flag, update `updated` and return the task to its previous column. Prints `TL-3: restored to todo` for a task in `todo`. Unknown and active task IDs fail. |
| `user list` | List registered people, their kind, display name and task count across all boards, including archived tasks. |
| `user add @name --kind human\|agent` | Register a new ID with optional `--name TEXT`, `--email ADDRESS`, `--github NAME`, and `--gitlab NAME`. Use `--no-github` or `--no-gitlab` to leave the corresponding username unset. |
| `user edit @name` | Change `--name TEXT`, `--email ADDRESS`, `--github NAME`, `--gitlab NAME`, or `--kind human\|agent`. Use `--no-name`, `--no-email`, `--no-github`, and `--no-gitlab` to clear the corresponding field. |
| `user import --from-git [--dry-run] [--no-emails]` | Propose human members from local Git history reachable from `HEAD`. Use `--dry-run` to preview without writing. Use `--no-emails` to omit every email. |
| `user rename @old @new` | Change an ID and update its assignments across all boards, including archived tasks. |
| `user remove @name` | Remove an unused ID. Pass `--clear` to remove its assignments as well. |
| `priority list` | List configured priorities in order, with any color and animation overrides. |
| `priority add NAME` | Add a priority at the end. Use `--color COLOR` for a palette name or a quoted hex color and `--animate true` or `--animate false` for animation. |
| `priority rename OLD NEW` | Rename a priority and its assignments on boards using the edited list, including archived tasks. Set `--color COLOR` or `--animate true\|false`. Use `--clear-color` or `--clear-animation` to restore the default for that ID. Use the same name twice to change appearance alone. |
| `priority move NAME up\|down` | Move a priority one place in the list. |
| `priority remove NAME` | Remove an unused priority. Pass `--clear` to clear its assignments as well. |
| `config name NAME` / `config name --clear` | Set the project name or restore the repository folder name. |
| `config id-prefix PREFIX` | Set the prefix for new task IDs on all boards. Existing IDs and file names stay the same. |
| `config done-statuses [STATUS...]` | Replace the list of columns skipped by `next`. Supply configured status IDs, for example `tasklode config done-statuses done cancelled`. Pass no IDs to clear the list. |
| `renumber [--dry-run]` | Repair duplicate IDs across all boards, including archived tasks. Use `--dry-run` to preview and `--json` for an array of changes with `old_id`, `new_id`, `old_path` and `new_path`. |
| `validate` | Check every configured board, including archived tasks. Skip ordinary notes. Report invalid tasks, duplicate IDs across boards, unknown assignees, statuses and priorities for the task’s board, unknown link IDs, and link cycles. An area missing from the task’s board settings or an in-progress or done task with unfinished prerequisites produces a warning with exit code 0 when there are no errors. Prints `ok: N tasks in M boards` on success. Invalid `start` and `scheduled_moves.at` timestamps also produce warnings. Validation is read-only. |
| `self-update [--check] [--version TAG]` | Check for or install a published release for the running binary's target. See [Update Tasklode](#update-tasklode). |
| `serve [--all]` | Start the local board server and print its URL, `http://tasklode.localhost:4280/` by default. Set `--port N` to change the port, `--port 0` for a free port, or `--read-only` to refuse edits through the server. With no repository discovered, single-repository serving uses the current directory. `--all` serves the registered repositories and opens the browser in an interactive terminal unless `--no-open` is set. |
| `service add [PATH]` | Register a configured repository. Omit the path to discover it from the current directory. Adding the same repository again leaves the list as it was. |
| `service remove [PATH]` | Remove a repository from the list. Omit the path to discover it from the current directory. |
| `service list` | Show repository paths and their direct addresses on the default port. |
| `service install` | Register and start the current user's login service. Also register the current repository when it has a Tasklode config. |
| `service uninstall` | Stop and unregister the login service. Keep the repository list. To clear it, run `tasklode service list` and remove each entry with `tasklode service remove PATH`. |
| `service status` | Show login registration, whether the multi-repository server responds on port 4280, the log path, and the repository list. |

For `new` and `edit`, pass `--body TEXT` for inline Markdown or `--body-file PATH` for a UTF-8 file. Use `--body-file -` to read stdin. An empty `--body ''` clears the body on edit.

`init` creates the columns `todo`, `in-progress`, `review`, and `done`, with `done` as the only completed status. The default priorities are `critical`, `high`, `medium`, and `low` in descending order. Board paths must be relative to and resolve inside the repository and cannot contain `..` components. After a manual `init`, run `tasklode validate` and `tasklode`.

Run `tasklode adopt docs/todo --dry-run` before adopting a folder. If the folder is missing from configuration, add it in **Settings → Board → Boards** or under `boards` in `.tasklode/config.yml`. Adoption adds a frontmatter block where needed and fills missing `type`, `id`, and the configured title, status and creation date fields. It keeps existing frontmatter, the Markdown body, and the file path. The default title comes from the first `# ` heading or the filename stem. The default status is the first column and the creation date comes from the first Git commit for the file, with today's UTC date as a fallback.

Adoption leaves complete tasks alone and lists skipped files with a different type or a symbolic link. Files with broken YAML, invalid existing values, or conflicting IDs are reported and left in place. Other eligible files are processed. Review the report and run `tasklode validate` after adoption. Adoption does not use `--as`.

The line editor can add fields to a flow-style YAML mapping during adoption. To edit those fields later through Tasklode, first convert that mapping to block style.

Without `--version V`, `edit` reads the current task and uses that version in the write. Pass an earlier version to check that the task still matches what you reviewed. After a conflict, read the task again and review the change before retrying.

A writable server repairs duplicate IDs at startup and after disk changes, even with no browser open. CLI write commands that operate on a board or its configuration can repair duplicates automatically. Commands that take a task ID report a collision for the requested ID before editing it. Repairs record `system` or the supplied `--as` member. Use `renumber --dry-run --json` to inspect the proposed repairs without writing. `validate` and `serve --read-only` leave the files untouched. See [task IDs and collision repair](task-format.md#duplicate-task-ids).

Use `tasklode board list` to see board IDs. The `priority` subcommands and
`config done-statuses` accept `--board ID` and otherwise use the default board.
They edit the board’s own list when present, or the shared list when inherited.
Use Settings → Board or edit `.tasklode/config.yml` to create or remove overrides.
`tasklode board rename OLD NEW` carries member preferences to the new ID.
See the [board settings example](task-format.md#board-settings).

Use `--dry-run` on board changes to validate and preview without writing. Use `--json` for structured output. `tasklode help` groups commands by job, and `tasklode help agents` shows the agent workflow.

## First run

Run `tasklode` or `tasklode setup` from the directory you want to configure. Discovery walks nested folders, respects repository `.gitignore` rules, and skips symbolic links and `.git`, `.tasklode`, `node_modules`, `target`, `dist`, and `vendor`. When the config is missing, discovery also checks `.tasklode/boards/` for existing Tasklode files and offers any existing task folder first. Other candidates are ranked by name, content, and recency. The wizard lists up to five ranked candidates plus siblings in their task-list families.

Enter comma-separated numbers to select several task lists. For example, `TODO.yml`, `TODO-www.yml`, and `TODO-quark.yml` can become one board with the areas `todo`, `www`, and `quark`, or three boards with IDs `todo`, `todo-www`, and `todo-quark`. The first source names a combined board. New folder names use lowercase safe characters. If a folder is taken, setup chooses a free suffix. Existing board IDs are kept. An empty wizard board starts at `.tasklode/boards/todo`.

An existing Tasklode folder is configured in place. Its task files and IDs are kept. For ordinary Markdown notes, setup previews adoption and writes adopted copies to a new folder.

| Setup flag | Behavior |
|---|---|
| `--yes` | Accept without prompts. If a source is omitted, use the first candidate or create an empty board. |
| `--source PATH` | Select a list or notes folder inside the repository. Repeat for several task lists. |
| `--boards one\|separate` | Choose one board with areas (default) or one board per source. |
| `--empty` | Create an empty board instead of using a source. |
| `--existing-folder PATH` | Set up a folder of Tasklode files in place when the repository has no config. |
| `--add` | Append boards to an existing `.tasklode/config.yml`. |
| `--mark-migrated` / `--no-mark-migrated` | Set the migration-header choice. The default is yes. CSV stays unchanged because CSV has no standard comment syntax. |
| `--person ID` / `--agent ID` | Register members during setup. Both flags can be repeated. With `--yes`, setup skips registration unless IDs are provided. |
| `--no-serve` | Finish after writing setup files. By default setup starts a local server. In a terminal it also opens the browser unless `--no-open` is set. |
| `--undo [--force]` | Undo the latest setup or board add. Force permits discarding edits to generated files or settings. |

In a non-interactive shell, pass `--yes` to apply a setup. Without it, setup previews candidates and exits with code 1.

```sh
tasklode setup --yes --no-serve --source TODO.yml --source TODO-www.yml --boards one --no-mark-migrated
tasklode setup --add --yes --no-serve --source docs/TODO.yml --mark-migrated
tasklode board add support --folder boards/support --import support.yml --format yaml
```

Setup can add a `MIGRATED TO TASKLODE` header to an imported list, with the date, number of imported tasks, and destination folder. The source content below the header keeps its original bytes. Scripted `board add` and standalone `import` leave the source as it was. In **Settings → Board → Boards**, **Add board from a file** previews the same import used by `board add` and offers to add the header. CSV sources are kept as-is so they remain readable by CSV tools.

Run `tasklode setup --undo` from the same directory or pass the same `--root`. Undo uses the latest setup manifest in `.tasklode/`, removes the files and empty folders created by that operation, restores earlier settings, and strips the migration header while keeping the source content. When the header itself has changed, restore it before retrying. Undo refuses to discard edits to recorded task files or settings without `--force`. Files added since setup remain in place.

## Background service

`tasklode service install` registers `tasklode serve --all --no-open` using a systemd user unit on Linux, a LaunchAgent on macOS, or a per-user Scheduled Task on Windows. The service uses port 4280 and binds only to `127.0.0.1`. When run outside a configured repository, installation warns that no repository was added. Run `cd your-repo && tasklode service install` or `tasklode service add PATH` to register one. Installation requires a logged-in user session with the platform's service manager. Use `tasklode serve --all --no-open` to run the same server in the foreground without registering it.

When the multi-repository server is already on port 4280, single-repository startup picks a free port by default. An explicit `--port` still uses the given value.

The user-level list is stored in `$XDG_CONFIG_HOME/tasklode/repos.json` on Linux (defaults to `~/.config/tasklode/repos.json`), `~/Library/Application Support/tasklode/repos.json` on macOS, or `%APPDATA%\tasklode\repos.json` on Windows. Add and remove repositories while the server is running. Reload an open page to refresh the switcher. Each board uses the configuration and Git working copy of its repository. Repositories with a missing folder or missing `.tasklode/config.yml` are skipped. The repository picker, `tasklode service status`, and `tasklode status` show a warning. A restored repository is available again on reload without restarting the service. Remove a stale entry with `tasklode service remove PATH` using the path shown by `tasklode service list`.

At `http://tasklode.localhost:4280/`, choose a repository in the header. The browser remembers the choice. A registered repository also opens directly at `http://<slug>.tasklode.localhost:4280/`. Slugs come from folder names, with numeric suffixes for collisions. Removed addresses stay unassigned to keep old links from opening the wrong repository. Run `tasklode service list` for the assigned addresses.

The service writes `service.log` under `$XDG_STATE_HOME/tasklode/` (defaults to `~/.local/state/tasklode/`) on Linux, `~/Library/Logs/tasklode/` on macOS, or `%LOCALAPPDATA%\tasklode\Logs\` on Windows. The install scripts default to leaving start at login disabled. Set `TASKLODE_AUTOSTART=1` to enable it in an unattended install.

## Update Tasklode

`tasklode self-update` checks the GitHub release list, including pre-releases, and installs the newest published release if its version is newer. Use `--check` to see the selected version and a link to the release notes without downloading an archive or changing files. To select a specific release, pass `--version TAG` or set `TASKLODE_VERSION`. An explicit tag can also select an older version, and the flag takes precedence over the environment variable.

After replacing the executable, Tasklode restarts the current user's login service if it is running. It checks the version at `/api/about` on port 4280 before reporting success. Use `--no-restart` to leave the service running on the previous version. A stopped service stays stopped.

If Tasklode cannot restart the service or confirm the version, it prints a manual restart command. The update still exits successfully. Verification requires at least one available registered repository. With `--json`, service messages go to stderr.

Checks run only on request. Even with `--check`, the updater asks `api.github.com` for the release list or the selected tag. It sends `User-Agent: tasklode`. The install commands in the README fetch the scripts from `raw.githubusercontent.com`. The scripts skip the API lookup when `TASKLODE_VERSION` is set.

When installing a release, both the scripts and the updater request the platform archive and `SHA256SUMS` from `github.com` and follow download redirects. The URLs identify the release tag and the archive name identifies the OS and CPU architecture. GitHub receives the client IP and HTTP headers. These requests include no task content or local repository paths.

Updates use `curl` and `tar` and verify the archive against the release's `SHA256SUMS` before replacing the running executable. The install directory must be writable. On Windows, the previous executable is kept as `tasklode.exe.old` until the next update.

```sh
tasklode self-update --check
tasklode self-update
tasklode self-update --no-restart
tasklode self-update --version v0.0.4
```

## Import a list

Pass a UTF-8 source file or a Backlog.md directory. Each new Markdown file uses the board's folder and its [configured frontmatter keys](task-format.md#3-fields). The source stays byte-for-byte unchanged. Use `--status S` to send every item to a particular column, or let the source format choose. Open items without an explicit status go to the first column. Completed GFM, YAML, todo.txt, GitHub and Backlog.md items go to the first column listed on the board that is in `done_statuses`. Supply `--status` if there is no done column.

- **`gfm`** reads Markdown list items marked with `[ ]`, `[x]`, or `[X]`. It uses the nearest preceding Markdown heading as an area when its name exactly matches a configured area, or as a tag otherwise. Registered `@mentions` become assignees. A `due:YYYY-MM-DD` token or a standalone ISO date sets the due date. Indented continuation lines become the body.
- **`csv`** requires a header with `title`. Optional columns are `status`, `assignees`, `priority`, `tags`, `due`, `area`, and `body`. Separate multiple assignees or tags within a field with commas or semicolons. Quote fields containing commas, line breaks or double quotes, and double literal quotes inside quoted fields. Unknown column names are reported.
- **`yaml`** reads a top-level list or a list under `items`, `tasks`, `todos`, or `entries`. It accepts `title`, `name`, or `summary` for the title and `status` or `state` for the column. The values `done`, `closed`, and `completed` map to the first completed column. It reads `priority`, `area` / `category` / `project` / `labels`, and `due` / `deadline`. For a label list, the first usable label supplies the area when no area is set, and the labels also become tags. It places `notes` / `description` / `body` in the Markdown body and `path` / `link` / `url` on a `Docs:` line.
- **`todotxt`** treats a leading `x` followed by whitespace as completed. Leading completion and creation dates are skipped. Priorities `(A)`, `(B)`, and `(C)` become `critical`, `high`, and `medium` when those priorities are listed in the configuration. Projects (`+website`) and contexts (`@home`) become tags. A `due:YYYY-MM-DD` token sets the due date.
- **`github`** reads a local JSON array exported by GitHub CLI. Each issue becomes a task with its title, body, issue number, URL and creation date. Open issues go to the first column and closed issues to the first completed column. Diagnostics count issues from 1, even in a single-line export.
- **`backlog-md`** accepts either the project’s `backlog/` directory or its `tasks/` subdirectory. It reads `task-*.md` in filename order, counting files from 1. It keeps Markdown sections and the creation date. To Do goes to the first column, In Progress and Review use matching columns when available, and Done uses the first completed column. Priorities `high`, `medium` and `low` carry over when configured. Dependencies with a unique target in the same import become new IDs in `blocked_by`. Other references stay in the body.

Both formats turn labels into tags and match assignees to `@login` IDs in `.tasklode/users.yml`. Unknown assignees produce warnings and the task is still imported. Use `--status` to override all source states, including completed items.

Run the export separately with GitHub CLI. Only the `gh` command contacts GitHub. Tasklode reads local files and never fetches issue URLs.

```sh
gh issue list --state all --limit 1000 \
  --json number,title,body,state,labels,assignees,createdAt,closedAt,url > issues.json
tasklode import issues.json --format github --dry-run
tasklode import issues.json --format github
tasklode import backlog/tasks --format backlog-md --dry-run
tasklode board add garden --folder boards/garden --import backlog --format backlog-md
```

CSV and YAML imports append non-empty unmapped values in one HTML comment at the end of the body, with one line per field. For example, `<!-- imported: checkbox: true -->`. The comment is visible in the raw editor and hidden in the Markdown preview.

CSV and YAML imports trim and lowercase new area names, deduplicate them, and add them to `config.yml`. If a matching area already exists, tasks use its configured spelling. A dry run leaves the config unchanged. A long or multiline title is shortened to one line, and its full text is placed at the top of the body.

Exact titles already on the board, including archived tasks and duplicates within the source, are skipped and reported. Both runs show counts by column and report warnings and rejected items by line number with a short reason. A CSV row with a multiline field uses its first line number. An unmapped item causes exit 1 while other valid items are processed. With `--json`, read `columns`, `created`, `areas`, `unknown_columns`, `warnings`, `skipped`, and `problems`. Use `--as` to attribute the created files to a registered member.

```bash
tasklode import TODO.yml --format yaml --board main --dry-run
tasklode import TODO.md --format gfm --board main --as @migration-helper
```

### Write your own adapter

Without Rust, export your data to CSV or YAML. For example, rename a spreadsheet’s subject column to `title` and its notes column to `body`, then save it as `garden.csv`.

```csv
title,priority,body
Plant mint,high,"Use a pot, near the window."
```

Check the result with `tasklode import garden.csv --format csv --dry-run`. Remove `--dry-run` to write the tasks.

For a native format, add a module under `crates/tasklode-core/src/import/` following `github.rs`. Register the module, enum variant, public name in `ImportFormat::ALL` and dispatch arm in `ImportFormat::parse`. Return one `Item<Row>` per entry with its one-based position and either a `NewTask` wrapped in a `Row` or an error. Add recoverable issues to `report.warnings`. Use the adapter context for column and member lookup. Leave duplicate checks, validation, ID allocation and file writes to the shared importer.

Add a display name in CLI setup and an option in `BoardImportDialog`. Keep source marking disabled for formats that cannot safely contain a migration header. Test a dry run, the files it would create, repeated imports and unchanged source bytes.

## Import members from Git

`tasklode user import --from-git` reads authors from local history reachable from `HEAD`, including aliases Git resolves through mailmap. It merges addresses ignoring ASCII case and skips addresses already in `users.yml`. It derives a lowercase member ID from each author's name and adds a numeric suffix if that ID is taken. GitHub noreply addresses also supply the GitHub username. Preview before repeating an import because an author whose email was omitted can appear again.

Everyone who can read the repository can read addresses in `users.yml`. Use a GitHub or GitLab noreply address to keep your personal email private. Import keeps hosted forge noreply addresses by default and asks before keeping each personal address. The default answer is no, and non-interactive runs omit personal addresses. `--no-emails` omits all addresses without prompting. Privacy notices appear on stderr, including when stdout contains JSON.

```bash
tasklode user import --from-git --dry-run --json
tasklode user import --from-git --no-emails
```

## Schedule work

```sh
tasklode edit TL-3 --start 2027-01-04
tasklode schedule TL-3 --at 2027-01-06T16:30+01:00 --from review --to in-progress
tasklode show TL-3 --json
tasklode schedule TL-3 --clear
tasklode edit TL-3 --no-start
```

Use a date for midnight UTC or an ISO timestamp with `Z` or an explicit offset. A writable server [executes due moves](task-format.md#scheduling) even if it was offline at the deadline. The example returns the task to In progress only if it is in Review at the check.

## Claim and hand off work

`claim` and `next --claim` require a registered `--as` member. They move the task to the first non-done column after its current one that has `in_progress: true`, the ID `in-progress`, or the name `In progress` (case-insensitive). If no column qualifies, they use the second configured column if it is non-done. A task in a done column or a board without a suitable target is refused. A task with assignees already in an in-progress column, including the fallback when it applies, returns exit 3, as does a conflicting file change. Existing assignees are kept when a claim succeeds. Choose another task after a claim conflict.

`next --claim` uses the same ordered queue as `next`, skipping tasks already assigned in progress before ranking candidates. A conflicting write after selection still returns exit 3. Set `columns: []` under `next` to select no work by default. Use `claim ID` to select a task by ID.

`handoff` moves the task to `handoff.status` from `config.yml`. Without that setting, it moves to the column immediately after its current one. Pass `--status S` to override the destination, including when you want to keep the current column. From the last column, either a configured target or `--status` is required. Pass each outcome, check, skipped check and decision as a separate flag. A second handoff replaces the previous section. The rest of the Markdown body stays byte-for-byte unchanged.

```bash
tasklode next --claim --as @coder-bot --json
tasklode handoff TL-3 --as @coder-bot --done 'Updated the parser' \
  --checked 'cargo test' --not-checked 'Browser' --ask 'Which default should we use?'
```

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | Validation problems, an invalid request, or a refused operation |
| `2` | Command-line usage error, or `init` found an existing config |
| `3` | File changed on disk, or the task could not be claimed because it is already assigned in progress or being written |

In text mode, command errors are printed as one line on stderr beginning with `error: `. Import reports its per-item diagnostics in the report on stdout. Errors referring to a file include its path.

With `--json`, read the result on stdout on success. On failure, read the JSON error on stderr, for example `{"error":{"code":"no_work","message":"no task"}}`. Branch on the stable `error.code` field. The human-readable `message` can change. Failed `validate`, `import` and `adopt` operations can also return a detailed report on stdout.

| Error code | Exit | Meaning |
|---|---|---|
| `no_work` | 1 | No task matches the queue and filters. |
| `not_found` | 1 | The requested task, board or other resource does not exist. |
| `invalid` | 1 or 2 | Invalid request or report problems (1), or invalid command syntax (2). |
| `refused` | 1 or 2 | The operation is disallowed (1), or `init` found an existing config (2). |
| `busy` | 1 | Another write holds a lock or temporary file outside a claim. |
| `file` | 1 | A file, configuration or system operation failed. |
| `conflict` | 3 | The file changed or the claim conflicts with another assignment or write. |

## JSON output

Task writes by ID and `new` identify the task by ID, board and title. Text output shortens long titles to 60 terminal columns, while JSON includes the full title.

| Command | Value |
|---|---|
| `version` | `{ "version": string }` |
| `init` | `{ "board": string, "created": [string], "next": [string] }` with the board folder, created repository-relative paths, and suggested commands |
| `adopt` | `{ "dry_run": boolean, "changes": [{ "path": string, "added": [[key, value]] }], "skipped": [{ "path": string, "error": string }], "problems": [{ "path": string, "error": string }] }`. Each added field is a pair of strings. Paths are relative to the repository. |
| `list` | Array of cards in the same shape as `GET /api/boards/{id}`'s `cards` array |
| `show`, `next` | Task details in the same shape as `GET /api/boards/{board}/tasks/{id}`, plus the `board` ID |
| `edit`, `schedule`, `note`, `claim`, `handoff`, `link`, `unlink` | Updated task details, including `board` and `title`, as with `show` |
| `new` | `{ "id": string, "path": string, "board": string, "title": string }` |
| `move` | `{ "id": string, "status": string, "previous_status": string, "board": string, "title": string }` |
| `archive` | `{ "id": string, "archived": true, "board": string, "title": string }` |
| `restore` | `{ "id": string, "status": string, "archived": false, "board": string, "title": string }` |
| `user list` | Array of members with `id`, `kind`, nullable `name`, optional `email`, `github`, and `gitlab`, and `task_count` |
| `user add\|edit\|rename\|remove` | `{ "id": string }` with the resulting ID for a rename |
| `user import --from-git` | `{ "imported": [id, ...] }`. With `--dry-run`, an array of proposed members with `noreply` and `keep_email` flags. |
| `priority list` | Array of `{ "name": string, "color": string or null, "animate": boolean or null }` objects. Null means the priority uses its default for that field. |
| `priority add\|rename\|move\|remove` | No output on success |
| `config name\|id-prefix\|done-statuses` | No output on success |
| `validate` | `{ "ok": boolean, "tasks": number, "problems": [{ "path": string, "error": string, "warning"?: boolean }] }` |
| `self-update` | `{ "current": string, "release": string, "update_available": boolean, "updated": boolean, "release_notes": string }` |
| `status` | `{ "version": string, "service": { "installed": boolean, "running": boolean, "port": number, "url": string, "repositories": [{ "slug": string, "path": string, "url": string, "warning": string or null }] }, "repository": { "root": string, "url": string or null, "boards": [{ "id": string, "folder": string, "open_task_count": number }] } or null }` |
| `serve` | `{ "url": string, "read_only": boolean }` at startup |

For `status`, `repository` is null outside a configured repository. The board URL uses the registered service address when available or the default `serve` address. If the background service occupies the default port and the repository is unregistered, the board URL is null and `tasklode serve` prints the address when started. Custom and dynamically assigned ports are reported by `serve` at startup. A missing registered folder or configuration is marked in `warning`. Board counts follow `board list`.

A card has string fields `id`, `path`, `title`, `status` and `version`, string arrays `assignees`, `tags`, `blocked_by`, `blocks`, `next_steps`, and `previous_steps`, a boolean `ready`, nullable string fields `priority`, `due`, `rank` and `updated`, an optional `has_handoff: true` flag, and optional strings `area`, `start` and `updated_by`. A nonempty `scheduled_moves` array contains objects with `at`, `to` and optional `from` strings. The version is a hash of the full task file. Task details add the strings `created` and `body`. Paths are relative to the repository. `validate` counts each successfully parsed task file once, including archived tasks and tasks with duplicate IDs or unknown references. It emits its JSON report even when it finds problems.

When a `## Notes` section is present, task details include `notes` with `start`, `content_start`, and `end` offsets into `body` in UTF-16 code units.

With `--fields`, JSON objects contain only the named keys. `list`, `show`, and `next` accept `id,title,status,path,area,priority,assignees,tags,due,start,scheduled_moves,rank,updated,updated_by,version`. `show` and `next` also accept `board,created,body,notes`. Selected fields with no value are `null`. `show --body-only --json` returns the body as a JSON string.

## Agent workflow

See the [agent guide](agents.md) for the task workflow, a reusable skill and a snippet for project instructions.

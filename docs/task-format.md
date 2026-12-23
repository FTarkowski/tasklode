# Task file format — v0.1

> Status: agreed (2026-12-10). This is the contract between Tasklode and the files it manages. It must be settled before the board can write anything.

## 1. Repository layout

```
.tasklode/
  config.yml        # columns, fields, tags, rules, git settings, board definitions
  users.yml         # humans and agents (IDs, kind, optional email and forge usernames)
  preferences/
    anna.yml        # personal settings, one file per member
  boards/
    <board-id>/
      TL-1-short-title.md
      TL-2-another-task.md
```

- A **board** reads task files from a folder defined in `config.yml`.
- Tasklode rejects symbolic links in metadata paths, including `.tasklode/`, `config.yml`, `users.yml` and personal preferences.
- A board path in `config.yml` is relative to the repository root. It may point outside `.tasklode/` and must resolve inside the repository. Absolute paths and paths with a `..` component are rejected. Tasklode reads and edits the files where they are. [Decision 0011](decisions/0011-files-stay-in-place.md)
- A task file may be a symbolic link to a file inside the repository. Tasklode edits the target and keeps the link intact. The board skips links to files outside the repository.
- File name: `<ID>-<slug>.md`. The **ID in frontmatter is authoritative**. Editing the title leaves the file name as it is.

## 2. A task file

Tasklode scans Markdown files directly in the board folder. Markdown without YAML frontmatter, without a top-level `type` key, or with a type other than `task` is an ordinary note and is skipped. A file that declares `type: task` and fails validation is reported as invalid.

```markdown
---
type: task
id: TL-42
title: "Alert when the newest backup is older than 26 h"
task_status: in-progress
assignees: ["@coder-bot"]
priority: high
tags: [observability, backups]
due: 2026-12-20
rank: hzzzzz
blocked_by: [TL-4, TL-7]
next_steps: [TL-9]
related:
  - "docs/adr/0007-backup-alerts.md"
created: 2026-12-10
updated: 2026-12-10T14:02:00+01:00
updated_by: "@coder-bot"
---

## Description

What and why, in plain Markdown.

## Proof of work

Command output, test results, links to commits — required by some rules before `done`.

## Notes

- 2026-12-10 @coder-bot: started, see commit abc123.
```

## 3. Fields

| Field | Required | Written by Tasklode | Meaning |
|---|---|---|---|
| `type` | yes | on create | always `task` (lets tasks live next to other notes) |
| `id` | yes | on create or collision repair | unique per repository, written as `<id_prefix>-<number>` |
| `title` | yes | yes | card title |
| `task_status` | yes | yes | column; must be one of the statuses in `config.yml` |
| `task_area` | no | yes | optional area name from `areas` in `config.yml` |
| `assignees` | no | yes | user ids from `users.yml` (`@name`) |
| `priority` | no | yes | one of the priorities in `config.yml` |
| `tags` | no | yes | free labels |
| `due` | no | yes | ISO date |
| `start` | no | yes | Earliest date or timestamp for `next` and `next --claim` |
| `scheduled_moves` | no | yes | List of timed column changes with `at`, `to` and optional `from` |
| `rank` | no | yes | order inside a column: base-36 text (`0-9a-z`) compared as text; moving a card changes only its own rank, unless cards in the target column have no usable rank — then they get evenly spaced ranks once |
| `related` | no | preserved | links to docs, ADRs, other tasks (repository-relative paths or IDs) |
| `blocked_by` | no | yes | ordered list of task IDs that must all be done before this task is ready |
| `next_steps` | no | yes | ordered list of task IDs suggested after this task |
| `archived` | no | yes | `true` hides the task from the board; the file stays where it is |
| `created`, `updated` | yes / no | yes | ISO date / ISO datetime |
| `updated_by` | no | with `--as` or during collision repair | member ID or `system` for automatic collision repair and auto-archive |
| `status_since` | no | yes, on every column change and restore | ISO datetime when the task entered its current column; auto-archive counts from it, falling back to `updated`, then `created` |
| anything else | no | **never** | preserved byte-for-byte |

### Task IDs

The canonical form uses the repository's `id_prefix` from `config.yml` and a decimal number, for example `TL-42`. Use the full form in task fields, file names, the API, card URLs, git commit messages, and CLI output. Board and Table default to `#42` and can show `TL-42` through a personal preference. See [decision 0013](decisions/0013-personal-task-id-display.md).

The CLI and server share a lock file (`.git/tasklode-task-ids.lock`, or `.tasklode/task-ids.lock` when the root has no `.git` folder) while allocating IDs and writing new tasks, copies, imports and duplicate repairs in the same working copy. An import reserves one number per accepted row, so a failed write can leave a gap. If the lock stays busy for a second, retry the operation. The file stays in place after the lock is released; in `.tasklode/` it is excluded from commits made through the board.

#### Duplicate task IDs

When valid tasks share an ID after a merge, the file with the earliest `created` date keeps it. Ties use the byte order of repository-relative paths. The remaining files get new numbers in that same order, starting above the highest number on any board, including archived tasks. Tasklode edits the `id` and `updated_by` fields and renames each file with the new ID and its existing slug. `updated_by` records `system` or the registered member supplied with `--as`. Repair adds no timestamp, so identical files and attribution produce identical results across clones.

Links in `blocked_by` and `next_steps` store only IDs. A link to a duplicated ID always resolves to the task that keeps it. Edit the link explicitly if it was intended for one of the renumbered tasks. File paths in `related` and in Markdown can also need updating after a rename. Repair checks the versions of the files involved, refuses occupied destinations, and publishes each new file atomically. It rolls back completed renames on write failure when the files still match. A process interruption can leave a temporary file or interrupt rollback.

### Field notes

- The table gives the default frontmatter keys. Use `fields` in `.tasklode/config.yml` to map `status`, `assignees`, `priority`, `tags`, `due`, `title`, `created`, and `area` to keys already used by your notes. Tasklode uses the selected keys for reading, creating, adopting and editing files. For example, `fields: { assignees: owner, status: state }` reads and writes `owner` and `state` while keeping the default keys for the other fields.
- A mapping changes the key, while the value format stays the same. For example, `owner` still holds a YAML list of member IDs. Use distinct keys made of ASCII letters, digits, underscores or hyphens that YAML reads as plain text. The fixed task keys `type`, `id`, `rank`, `updated`, `updated_by`, `archived`, `related`, `blocked_by`, and `next_steps` are reserved. Changing the config does not rename existing keys.
- Use the **Area** field or `tasklode new --area AREA` and `tasklode edit ID --area AREA` to set the configured area key. Clear it in the card editor or with `tasklode edit ID --no-area`.

### Scheduling

```yaml
start: 2027-01-04
scheduled_moves:
  - at: "2027-01-04T09:00+01:00"
    to: in-progress
  - at: "2027-01-06T16:30:00Z"
    from: review
    to: in-progress
```

Both `start` and `at` accept `YYYY-MM-DD` (midnight UTC) or a timestamp with `T`, hours and minutes, optional seconds and up to nine fractional digits, and a required `Z` or `±HH:MM` offset. An invalid start triggers a validation warning and keeps the task out of the queue. Start does not change the column or prevent manual edits.

A writable server checks active tasks at startup, after file changes and every minute, before auto-archive. Column names in the example are IDs. An entry with `from` applies only while the current column matches. Unmatched entries remain pending. If several deadlines have passed, the latest matching entry wins (last in the list for ties). A successful move removes the matching entries due at that scan and records `status_since` on a column change. Future entries stay in the file.

The server writes as `system` and checks the file version, board locks and workflow rules. A human-only destination always refuses scheduled moves. Refused moves remain pending and appear in board diagnostics. The CLI and read-only servers never execute moves.

### Task links

Use full task IDs in `blocked_by` and `next_steps`. An omitted or empty list represents no links. IDs resolve across the repository, including archived tasks. A task is ready when every prerequisite is in a column listed in `done_statuses`. Archiving a prerequisite leaves its status and readiness effect intact. Suggested next steps are advisory and have no effect on readiness.

Tasklode computes `blocks` and `previous_steps` from the saved links. The list order is used when numbering Board arrows. A prerequisite points toward its dependent, and a suggested next step points away from the task that suggests it. Unknown IDs and directed cycles in these links are validation errors. An in-progress or done task with unfinished prerequisites produces a warning.

Link edits use the line editor and version-checked writes. Insertion checks both files before writing and rolls back an earlier write if the later write fails. A forced process exit between file replacements can interrupt rollback. See [decision 0015](decisions/0015-task-links.md).

## 4. Body sections

CSV and YAML imports, including setup, append non-empty unmapped fields in a single HTML comment at the end of the body. For example, `<!-- imported: checkbox: true -->`. Multiple fields use one line each. Mapped values are stored in their destination fields or body sections. The raw editor shows the comment and the Markdown preview hides it.

The MVP card panel can replace the whole Markdown body when the user explicitly saves a body edit. Field edits leave the body untouched. Section-specific operations use the headings below:

| Heading | Who writes | Rule |
|---|---|---|
| `## Description` | humans, agents | replace the description section |
| `## Proof of work` | agents, humans | may be required by a rule before a status change |
| `## Handoff` | agents, humans | replace the review handoff while leaving adjacent sections and spacing intact |
| `## Notes` | anyone | append-only from the UI/CLI/MCP (`- <date> @user: text`) |
| any other heading | — | left intact by section-specific operations |

A Handoff is an exact level-two ATX heading outside code fences and comments. Each CLI entry is written as `- Done: …`, `- Checked: …`, `- Not checked: …`, or `- Needs your decision: …`. The section runs until the next level-one or level-two heading or the end of the body. `tasklode handoff` replaces its content and moves the task in the same write.

## 5. Writing rules (round-trip guarantees)

1. Change only the keys that were edited; keep the order of all other keys, comments and formatting in the frontmatter.
2. Rewrite the body only on an explicit body edit. Section-specific operations change only the section being edited.
3. Write atomically (temporary file + rename) and refuse the write if the file changed since it was read (version check by content hash).
4. An invalid task file (such as bad YAML or an unknown status) is shown on the board with a diagnostic and is **read-only** until fixed. Other cards keep working. A task with an unknown status, for example after its column was removed, can still be moved to an existing column: with `tasklode move ID --status COLUMN` or with **Move to…** next to its diagnostic in the web UI.

## 6. `config.yml` (sketch)

```yaml
version: 1
name: North Garden             # optional project label
id_prefix: TL
statuses:                      # columns, in board order
  - todo                       # short form: the id only
  - queue
  - id: in-progress            # long form
    name: In progress          # label on the board (default: id)
    color: yellow              # palette name or "#rrggbb"
    description: Being worked on
    limit: 5                   # work-in-progress limit shown on the column
    in_progress: true          # eligible destination for claim
  - waiting
  - blocked
  - id: review
    review: true               # show handoff badges in this column
  - id: done
    auto_archive_days: 7       # archive tasks 7 days after they entered this column
  - cancelled
done_statuses: [done, cancelled]
respect_blocked_by: true       # skip tasks with unfinished prerequisites in next
next:
  columns: [queue, todo]        # eligible column IDs in search order
handoff:
  status: review               # target column ID
priorities:
  - critical                   # short form, the id stored in task files
  - id: high                   # long form
    color: orange              # optional palette name or "#rrggbb"
    animate: true              # optional boolean
  - medium
  - low
areas: [Platform, Website]
default_board: main            # optional CLI board ID
boards:
  - id: main
    path: .tasklode/boards/main
fields:
  status: task_status          # override to use an existing status key
  assignees: assignees
rules:
  transitions:
    todo: [in-progress]
    in-progress: [review, todo]
  required_sections:
    done: ["Proof of work"]
  human_only: [done]
git:
  mode: commit                 # off | commit | auto
  fetch_interval: 30s
  batch_window: 15s
```

The `version` and `git` keys in the sketch describe the planned format.

Set `name` to a single-line text label for the top bar, browser tab, and repository switcher. Tasklode uses the repository folder name when the label is missing or blank. Edit it in **Settings → Board** or with `tasklode config name NAME`. Use `tasklode config name --clear` or leave the settings field empty to restore the folder name. Saved labels are trimmed and limited to 60 characters without control characters.

### Workflow rules and board locks

Edit these settings in `.tasklode/config.yml` only. The CLI and web server enforce the same checks. A board inherits the repository’s entire `rules` mapping unless it supplies its own. Use `rules: {}` to clear all inherited rules. Every column ID must exist in the applicable `statuses` list, including on boards that inherit rules.

- `transitions` lists allowed destinations for each source column. An omitted source allows any destination. An empty list prevents leaving that column.
- `required_sections` lists headings for a destination. Each must have content in the saved body, including any body edit or handoff made in the same operation. Use an exact level-two heading such as `## Proof of work`. The first matching section ends at the next level-one or level-two heading. Whitespace and HTML comments alone do not count.
- `human_only` requires a member with `kind: human` in `users.yml`. Pass `--as @member` or select a member in the web app. Anonymous writes have no attributed member and cannot enter these columns. Local member IDs provide attribution, not authentication.

New, copied, adopted and imported tasks must satisfy destination requirements. They have no source column. Reordering within a column, editing without a status change, archiving and restoring in place skip transition checks.

```yaml
boards:
  - id: main
    path: .tasklode/boards/main
    locked: true
  - id: support
    path: .tasklode/boards/support
    rules:
      human_only: [done]
```

With `locked: true`, everyone can still read the board. Tasklode refuses changes to its tasks and board settings, including shared settings it inherits, and skips automatic archiving. This also applies to agents and CLI writes. The default is `false`. A board can override a repository default with `locked: false`. Unlock the board in the config file. The lock cannot prevent direct filesystem edits.

### Board settings

Each entry in `boards` can set `areas`, `statuses`, `done_statuses`, `priorities`,
`next`, `handoff`, `respect_blocked_by`, `rules` and `locked`. Omit a key to inherit the repository
value. An empty list replaces the repository list. As with repository defaults,
`priorities: []` allows arbitrary priority values. A board with `statuses: []`
has no columns and cannot accept new tasks until a column is added. Areas can be
shared by multiple boards. Priority colors and animations follow the priority list.
A prerequisite counts as done according to its own board’s `done_statuses`.
Inherited queue columns that are absent from a board are skipped. An inherited
handoff target absent from the board falls back to the next column.

```yaml
id_prefix: TL
statuses: [todo, done]
done_statuses: [done]
areas: [Platform]
priorities: [high, low]
boards:
  - id: main
    path: .tasklode/boards/main
  - id: support
    path: .tasklode/boards/support
    areas: []
    statuses: [incoming, reviewing, resolved]
    done_statuses: [resolved]
    priorities:
      - id: urgent
        color: red
        animate: true
      - normal
    next:
      columns: [incoming]
    handoff:
      status: reviewing
```

Tasklode can edit block board mappings, as above, and single-line flow mappings.
In **Settings → Board** you can copy the effective settings or return each group
to repository defaults. Returning to defaults requires that existing assignments
remain valid. Editing an inherited list updates the repository defaults.
Renames and removals affect task assignments only on boards using the edited list.

A column can only be deleted when no task file uses it (archived ones included). New tasks get the next free number after the highest ID on any board and a file name `<ID>-<slug>.md` made from the title. The prefix starts with A–Z and has up to ten uppercase letters or digits. Change it in **Settings → Board** or with `tasklode config id-prefix PREFIX`. The configured prefix applies to newly allocated IDs, including repairs. Numbering continues across prefixes.

See [collision repair](#duplicate-task-ids) for IDs allocated after a merge.

Columns can declare `in_progress: true` for claim or `review: true` for handoff badges. Tasklode also recognizes the conventional IDs `in-progress` and `review` or the names **In progress** and **Review**.

The CLI skips `done_statuses` when choosing work with `next`. When the key is absent, it skips `done` and `cancelled`. Set the list with `tasklode config done-statuses [STATUS...]`. With no status IDs, the command stores an empty list.

Edit `next.columns`, `respect_blocked_by`, and `handoff.status` in **Settings → Board → Agent queue** or in `.tasklode/config.yml`. These settings apply to all boards in the repository. Set `respect_blocked_by: false` to include blocked tasks in `next` and allow claiming them. The default is `true`. Use configured column IDs and list each ID at most once in `next.columns`. When `next.columns` is absent or null, `next` searches only the first non-done column in board order. An empty list selects no columns. When `handoff.status` is absent or null, `handoff` moves the task to the column immediately after its current one. Explicit `--status` flags override these settings. Clear any queue references to a column before deleting it.

Set `default_board` to the ID of the board the CLI should use for `list`, `next`, `new`, and `import` when `--board` is omitted. If the key is absent or the ID is no longer listed, the CLI uses the first board under `boards`.

Use **Settings → Board → Boards → Change folder** to update a board's `path`. Tasklode starts reading the new folder and creates it if needed. The old folder and its files stay on disk.

Area names are stored as text. Renaming or deleting an area in **Settings → Board** updates its assignments on every board, including archived tasks. Editing the configuration file directly changes the list. Existing assignments keep their stored name until changed or cleared.

`auto_archive_days` is off by default and can be set on any column, including board-specific columns. A task in that column is archived once the given number of calendar days has passed since `status_since`. Counting uses dates in the file, not a running timer: if Tasklode was not running on the deadline, a writable server archives the task on its next check (at startup, after file changes, and every minute). Archived tasks keep their file and column; restoring one returns it to the same column and starts a new count. Read-only servers and the CLI never archive automatically.

Status ids are what task files store, so renaming a column (`name`) never touches a task file. Palette colors: `gray`, `blue`, `green`, `yellow`, `orange`, `red`, `pink`, `purple`; each UI theme has its own shade of them. Changing a column in the UI rewrites only the `statuses` key of `config.yml` (comments inside that list block the edit).

Priorities are listed in descending order. When adding the first configured priority, Tasklode keeps existing task priorities in the list. Rename updates matching task files across all boards, including archived tasks. Removing an in-use priority requires explicitly clearing its assignments. Status and priority changes preserve unrelated config keys. A priority edit is refused if the list contains a comment that would be lost or if an invalid task might still use a priority being renamed or removed.

Short and long entries can appear in the same list. Each omitted appearance field uses the default for its ID. To clear an animation override, select **Default** in Settings or use `tasklode priority rename NAME NAME --clear-animation`. `critical` is red and animated, `high` is yellow and animated, `medium` is blue and still, and `low` is gray and still. Custom IDs default to gray and still. Task files store the ID as a string. See the [priority standard](decisions/0012-priority-standard.md).

## 7. `users.yml`

```yaml
users:
  - id: "@alex"
    name: Alex
    email: alex@example.invalid
    github: alex-example
    gitlab: alex.example
    kind: human
    role: owner
  - id: "@coder-bot"
    kind: agent
    role: contributor
  - id: "@review-bot"
    kind: agent
    role: contributor
```

Each entry has an `id` and a `kind` (`human` or `agent`). The display `name` and `email` are optional. Email is compared with `git config user.email` ignoring ASCII case to identify the current member. A matching email must identify a single member. Use `tasklode user add` or `tasklode user edit` with `--email ADDRESS` to set the address, or `tasklode user edit @ID --no-email` to clear it. A browser can remember a fallback member if Git provides no match. New IDs start with `@`, then an ASCII letter or digit followed by up to 59 ASCII letters, digits, hyphens, underscores or periods. A supplied display name is a single line of up to 60 characters. An empty registry is `users: []`. The first add creates a missing registry.

Everyone who can read the repository can read email addresses in `users.yml`. Use a GitHub or GitLab noreply address to keep your personal email private. When you use an address for profile detection, set Git's `user.email` to the same address.

`github` and `gitlab` are optional usernames on GitHub.com and GitLab.com. Store the username by itself. GitHub allows 1–39 ASCII letters or digits with single hyphens between them. GitLab allows 2–255 ASCII letters, digits, underscores, hyphens or periods, starting with a letter or digit. Tasklode rejects a trailing period and the reserved suffixes `.git`, `.atom`, and `.png` for GitLab. The member ID remains the key used in task files.

**Settings → Members** and `tasklode user` edit this list. Renaming an ID updates its current assignments across all boards, including archived tasks. Removing an assigned user requires explicitly clearing its assignments. Historical notes and attribution retain the IDs they recorded. A member ID change also moves its preferences file, and refuses to replace an existing file for the new ID. Removing a member keeps the preferences file for possible reuse. The line editor preserves unedited keys and comments, including custom user fields such as `role`. It refuses changes it cannot preserve safely, such as deleting a user with comments inside its entry or editing a nonempty flow-style registry. A reference in an invalid task must be fixed before the ID can be changed or removed. Changes to assignments and the registry roll back on a failed write.

Credentials (tokens) are **never** stored here; in server mode they map to these ids from outside the repository.

## 8. `preferences/<id>.yml`

Commit `.tasklode/preferences/` with the rest of the board. The filename uses the member ID without its leading `@`, for example `anna.yml`. One file per member avoids conflicts between different members' preferences. These files contain personal settings and must never contain secrets.

```yaml
theme: tasklode           # tasklode | github
style: outlined           # outlined | elevated
mode: system              # system | dark | light
language: en
reduce_motion: false
show_avatars: false          # opt in to remote member avatars
card_open: double_click      # double_click | single_click
shortcuts_enabled: true     # true | false
activity_display: highlight_and_label # highlight_and_label | label | off
show_link_arrows: true      # show linked task arrows on the Board
link_arrow_seconds: 5      # visibility in seconds, from 1 to 30
edit_locked: false
home_board: main          # board ID, or null to use the first board
default_view:             # board ID → board | table
  main: table
hidden_columns:           # board ID → list of status IDs
  main: [cancelled]
hidden_fields:            # view and board ID → list of hidden fields
  "table:main": [tags, due]
card_fields: [status, area, id, priority, assignees, tags, due]
table_column_order: [id, title, area, status, priority, assignees, tags, due, updated]
task_id_display: short    # short | full
column_widths:            # Table field → width in CSS pixels
  title: 280
  status: 144
table_sort:               # board ID → Table field and direction
  main: "-due"
  other: null
board_sort:               # board ID → Board field and direction
  main: priority
board_column_sort:        # board ID → status ID → column override
  main:
    todo: "-due"
    done: manual
```

All keys are optional. Unset appearance fields use the defaults shown above. A board defaults to the Board view with all status columns visible. Table widths apply across boards for the current member. Accepted fields are `id`, `title`, `area`, `status`, `priority`, `assignees`, `tags`, `due`, and `updated`. Widths are integers from 56 to 800 inclusive. Fields without a saved width use the default layout.

Set `card_open` in **Settings → Appearance** to choose how pointer clicks open Board cards and Table rows. Keyboard activation and touch taps work in both modes. Set `shortcuts_enabled` to `false` to disable `/` for the filter and Ctrl/Cmd+C/V for copying and pasting cards. Keyboard navigation and menu actions remain available. Set `activity_display` to `label` to show recent external changes on Board cards with a label alone, or `off` to hide the activity. The default shows a label and a brief outline, subject to reduced motion.

The web app uses `home_board` when the URL has no `board` parameter. It opens the first listed board when the requested board is unavailable or no board was selected. The server accepts a configured board ID or `null` when saving this preference.

`table_sort` uses the same fields as `column_widths`. A field name sorts ascending and a `-` prefix sorts descending. A `null` or missing entry uses board order. A valid `sort` URL parameter takes precedence and is saved for that board.

`board_sort` uses `manual` (the default), `priority`, `due`, `created`, `updated`, `id`, or `title`. A `-` prefix reverses a field sort. `board_column_sort` accepts the same values. A `null` or missing column entry inherits the board's sort.

`card_fields` lists the visible card fields in order across boards. It accepts the fields shown above plus `updated` and `updated_by`. An empty list hides all eight fields. When the key is absent, cards use the order shown above. A legacy `hidden_fields` entry for `board:<board-id>` still applies to area, priority, assignees, tags, and due date.

`table_column_order` uses the same fields as `column_widths`. Fields omitted from the list follow in default order. Table visibility still uses `hidden_fields` for `table:<board-id>`. Include `id` there to hide the ID on that board. The title is always visible. Both ordered lists require distinct field names.

`task_id_display` controls the ID shown on cards and in Table across boards. It defaults to `short` (`#42`). Set it to `full` to show `TL-42`.

The server updates only supplied keys, board entries, and column widths, preserves unknown top-level keys, and uses an atomic write with a check for concurrent changes. Without a current member, the browser stores preferences locally. The current filter, sort, open card, and settings section are part of the URL.

## 9. Settled questions

See [decision 0007](decisions/0007-ids-archive-okf-fields.md).

- **ID allocation:** the next free number (highest existing + 1). Two offline clones can still produce the same ID; after a merge the duplicate is shown as an invalid file (§5.4) and fixed by renumbering one of the tasks.
- **Archive:** files stay in place; archiving sets `archived: true`. No moves, so links and `git log` keep working.
- **OKF fields:** only the fields marked required in §3. Other OKF fields (`description`, `timestamp`, …) are preserved but neither required nor written.

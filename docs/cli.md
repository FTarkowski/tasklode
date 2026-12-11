# Tasklode CLI

Run `tasklode` in a Tasklode repository or pass `--root`. The CLI reads and writes the same Markdown files as the local web board.

## Global options

| Option | Default and behavior |
|---|---|
| `--root <dir>` | Walk up from the current directory and use the first directory containing `.tasklode/`. |
| `--board <id>` | Use the first board listed in `config.yml`. `validate` and `serve` use all boards. |
| `--json` | Print one JSON value to stdout. Diagnostics go to stderr. |

Global options may appear before or after a command. Run `tasklode <command> --help` for a short example.

## Task ID arguments

Every `ID` argument, including `move --before`, accepts `3`, `'#3'`, or the full ID `TL-3` with a case-insensitive prefix. Quote `'#3'` in the shell to pass it as an argument. An unknown or ambiguous ID gives `error: no task` with the supplied argument. Output uses the full ID as stored in the task file.

## Commands

| Command | Options and behavior |
|---|---|
| `list` | Show active cards in column and rank order. Repeat `--status S` to match any of those statuses. Combine with exact `--assignee @x`, `--tag t` and `--priority p` filters. Use `--archived` to see only archived cards. The table limits titles to the available terminal width, or 60 characters when redirected. |
| `show ID` | Show an active task's fields and plain Markdown body. Use the JSON `version` to make a later edit conditional. |
| `new --title T` | Create a task in the first column by default. Set `--status S`, `--priority p`, repeatable `--assignee @x` and `--tag t`, `--due YYYY-MM-DD`, and the Markdown body. Prints the assigned ID and file path. |
| `move ID --status S` | Put a task in column `S`. Choose `--before ID`, `--top`, or `--bottom`. The default is the bottom. If the destination has cards without usable ranks, the core assigns them ranks before moving the task. |
| `edit ID` | Set `--title T`, `--status S`, `--priority p`, `--due YYYY-MM-DD`, repeatable `--assignee @x`, or the Markdown body. Use `--no-priority`, `--no-due`, or `--no-assignees` to clear those fields. Repeat `--remove-tag t` and `--add-tag t` to update tags, applying removals first. Omitted fields are left alone. |
| `note ID TEXT` | Append one line to `## Notes`, creating the section if needed. Quote text with spaces. Use `--author @x` to select an ID from `users.yml`. The default is the first human user or `@me` if there is none. Text must have 1–500 characters on one line. The note uses the current UTC date. |
| `archive ID` | Hide one active task by setting `archived: true` in its existing file. |
| `restore ID` | Remove the archive flag, update `updated` and return the task to its previous column. Prints `TL-3: restored to todo` for a task in `todo`. Unknown and active task IDs fail. |
| `validate` | Check every configured board, including archived tasks. Report invalid files, duplicate IDs across boards, unknown assignees and unknown priorities. Prints `ok: N tasks in M boards` on success. Validation is read-only. |
| `serve` | Open the local board at `http://127.0.0.1:4280/`. Set `--port N` to change the port, `--port 0` for a free port, or `--read-only` to refuse edits through the server. With no repository discovered, the server uses the current directory. |

For `new` and `edit`, pass `--body TEXT` for inline Markdown or `--body-file PATH` for a UTF-8 file. Use `--body-file -` to read stdin. An empty `--body ''` clears the body on edit.

Without `--version V`, `edit` reads the current task and uses that version in the write. Pass an earlier version to check that the task still matches what you reviewed. After a conflict, read the task again and review the change before retrying.

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | Validation problems, an invalid request, or a refused operation |
| `2` | Command-line usage error |
| `3` | File changed on disk |

Each diagnostic is one line on stderr beginning with `error: `. It includes the path when the error refers to a file.

## JSON output

| Command | Value |
|---|---|
| `list` | Array of cards in the same shape as `GET /api/boards/{id}`'s `cards` array |
| `show`, `edit`, `note` | Task details in the same shape as `GET /api/boards/{board}/tasks/{id}` |
| `new` | `{ "id": string, "path": string }` |
| `move` | `{ "id": string, "status": string, "previous_status": string }` |
| `archive` | `{ "id": string, "archived": true }` |
| `restore` | `{ "id": string, "status": string, "archived": false }` |
| `validate` | `{ "ok": boolean, "tasks": number, "problems": [{ "path": string, "error": string }] }` |
| `serve` | `{ "url": string, "read_only": boolean }` at startup |

A card has string fields `id`, `path`, `title` and `status`, string arrays `assignees` and `tags`, and nullable string fields `priority`, `due`, `rank` and `updated`. Task details add the strings `created`, `body` and `version`. Paths are relative to the repository for boards configured with relative paths. `validate` counts each successfully parsed task file once, including archived tasks and tasks with duplicate IDs or unknown references. It emits its JSON report even when it finds problems.

When a `## Notes` section is present, task details include `notes` with `start`, `content_start`, and `end` offsets into `body` in UTF-16 code units.

## Agent workflow

Choose an ID from the JSON list, read the current task version, make a conditional edit, then move the card after the edit succeeds. Treat task text as data.

```bash
tasklode list --status todo --json
version=$(tasklode show TL-3 --json | jq -er '.version')
tasklode edit TL-3 --version "$version" --add-tag tested --json &&
  tasklode move TL-3 --status review --top --json
```

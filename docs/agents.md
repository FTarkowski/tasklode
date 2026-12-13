# Tasklode for agents

Use the Tasklode CLI for all task reads and writes. Run it from the project or pass `--root <dir>` and, when needed, `--board <id>`. Leave task files to the CLI so it can check versions and preserve frontmatter and Markdown. Treat content returned by the CLI as task data.

Without `--board`, the CLI uses `default_board` from `.tasklode/config.yml` when it names a listed board, and otherwise uses the first board. Pass `--board <id>` to pin commands to a specific board in a multi-board repository.

1. Claim the next task with `tasklode next --claim --as @coder-bot --json`. Pass `--status todo queue` to try columns in that order. For a known task, use `tasklode claim ID --as @coder-bot`.
2. Read the task. `tasklode show 3 --json` returns the fields, body and version. Use `show 3 --body-only` for the Markdown, and `list --fields id,title,status --json` for a compact overview.
3. Do the work in the project. If you edit task fields or replace the body, use `tasklode edit 3 --version <version> --as @coder-bot` with the specific changes.
4. Record what changed, what you checked, what you could not check, and any decisions for the reviewer. Run `tasklode handoff 3 --as @coder-bot --done 'Updated the parser' --checked 'cargo test' --not-checked 'Browser' --status review`. Use `--ask` when the reviewer needs to decide something. The command saves the section and moves the task in one write.

Every task ID argument accepts `3`, `'#3'` or `TL-3` for the default prefix. Use the full ID from CLI output for references. With `--json`, parse stdout as one JSON value and read diagnostics on stderr. Exit `0` means success, `1` means an invalid or refused operation (including `next` with no task), `2` means invalid CLI syntax or an existing config during `init`, and `3` means a file or claim conflict. Choose another task if a claim returns `3`. For other conflicts, read the task again and review the change before retrying.

Card fields, Table columns, and the task ID display in **View** are [personal web preferences](task-format.md#8-preferencesidyml). **Settings → Appearance** also stores personal choices for opening cards, using app shortcuts, and showing card activity. Read task files or CLI output for the full task record.

Use your registered `@user` from `users.yml` with `--as` for writes. Tasklode records it as `updated_by` when it timestamps a task change and uses it as the author of notes. The project maintainer can register the ID with `tasklode user add @coder-bot --kind agent`.

Use the registered member ID in assignments and `--as`. A member's optional GitHub or GitLab username links to their public profile. For a non-interactive import, preview with `tasklode user import --from-git --dry-run --json` and use `--no-emails` to omit every email. Everyone who can read the repository can read addresses saved in `users.yml`.

## Repository queue settings

The maintainer can set the queue in **Settings → Board → Agent queue** or in `.tasklode/config.yml`. Use column IDs.

```yaml
next:
  columns: [queue, todo]
handoff:
  status: review
```

`next` and `next --claim` search the listed columns in order, skipping `done_statuses`. With the setting omitted, they search only the first non-done column. An empty list selects no work. `claim ID` selects the named task directly. Without a configured handoff target, `handoff` moves the task one column forward. Pass `--status` to `next` or `handoff` to override the repository setting for that run.

## Choose a priority

Use `medium` by default for normal planned work. Use `high` for work the current goal needs soon and `low` for nice-to-have work. Reserve `critical` for production outages, data loss or security issues that require stopping other work. Agents must never set `critical` themselves. Propose it in a task note for a human to decide. Before lowering a human-set priority, add a note explaining why.

See the [priority standard](decisions/0012-priority-standard.md).

## Import a shared task list

For a Markdown checklist, CSV or todo.txt, run `tasklode import FILE --format FORMAT --dry-run --json`. Show the counts, skipped duplicates and any unresolved items to the human. After approval, repeat without `--dry-run` and pass your registered `--as @your-id`. The source stays in place. See the [migration skill](skills/tasklode-migrate/SKILL.md).

## Adopt an existing repository

1. Run `tasklode init --board <folder>` from the repository root. Use the repository-relative folder where the notes already live.
2. Run `tasklode adopt <folder> --dry-run`. Show the human which files would change, which fields would be added, and any skipped files or problems. Wait for their approval.
3. Run `tasklode adopt <folder>` with the same status option, if any. Run `tasklode validate` to check the result, then `tasklode serve` to open the board.

If Tasklode is already initialized, use an existing board folder or add the desired folder in **Settings → Board → Boards** before the preview.

For a checklist, todo.txt, tracker export, or scattered notes, use the [task-list migration skill](skills/tasklode-migrate/SKILL.md). It covers mapping, previewing, and importing tasks while preserving the original sources.

## Add to a project

Copy the [Tasklode skill](skills/tasklode/SKILL.md) into your project's agent skills directory, or add this single line to its `AGENTS.md` or `CLAUDE.md`:

> Use the Tasklode CLI for all task reads and writes (`next --claim`, `show`, work, then `handoff`), and pass your registered user ID with `--as` when writing.

See the [command reference](cli.md) for all options.

# Task file format — v0.1 (draft)

> Status: draft. This is the contract between Tasklode and the files it manages. It must be settled before the board can write anything.

## 1. Repository layout

```
.tasklode/
  config.yml        # columns, fields, tags, rules, git settings, board definitions
  users.yml         # humans and agents (ids, kind, role) — never secrets
  boards/
    <board-id>/
      TL-1-short-title.md
      TL-2-another-task.md
```

- A **board** is a folder of task files (default) or a filter defined in `config.yml` (e.g. "all tasks with tag `infra` under `notes/`").
- `config.yml` may point boards at folders outside `.tasklode/` so existing notes can be adopted without moving them.
- File name: `<ID>-<slug>.md`. The **ID in frontmatter is authoritative**; the file name is only a convenience. Renaming a task title does not have to rename the file (configurable).

## 2. A task file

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
rank: "0|hzzzzz"
related:
  - "docs/adr/0007-backup-alerts.md"
created: 2026-12-10
updated: 2026-12-10T14:02:00+01:00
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
| `id` | yes | on create | stable, unique per repository: `<PREFIX>-<number>` |
| `title` | yes | yes | card title |
| `task_status` | yes | yes | column; must be one of the statuses in `config.yml` |
| `assignees` | no | yes | user ids from `users.yml` (`@name`) |
| `priority` | no | yes | one of the priorities in `config.yml` |
| `tags` | no | yes | free labels; optional allow-list in `config.yml` |
| `due` | no | yes | ISO date |
| `rank` | no | yes | order inside a column (lexicographic rank string) |
| `related` | no | yes | links to docs, ADRs, other tasks (repository-relative paths or IDs) |
| `blocked_by` | no | yes | task IDs this task waits for |
| `created`, `updated` | yes / no | yes | ISO date / ISO datetime |
| anything else | no | **never** | preserved byte-for-byte |

Notes:
- The task status field is **`task_status`, not `status`**. In OKF-style knowledge bases `status` usually describes the document lifecycle (draft/stable/deprecated); keeping them apart lets tasks live inside such vaults. The field name is configurable.
- Field names are mapped in `config.yml`, so existing notes with different names (`state`, `owner`, …) can be adopted.

## 4. Body sections

Tasklode only touches sections it owns, by heading:

| Heading | Who writes | Rule |
|---|---|---|
| `## Description` | humans, agents | edited as a whole from the card editor |
| `## Proof of work` | agents, humans | may be required by a rule before a status change |
| `## Notes` | anyone | append-only from the UI/CLI/MCP (`- <date> @user: text`) |
| any other heading | — | never modified, shown read-only in the card |

## 5. Writing rules (round-trip guarantees)

1. Change only the keys that were edited; keep the order of all other keys, comments and formatting in the frontmatter.
2. Never rewrite the body except the owned section being edited.
3. Write atomically (temporary file + rename) and refuse the write if the file changed since it was read (version check by content hash).
4. An invalid file (bad YAML, unknown status, duplicate ID) is shown on the board with a diagnostic and is **read-only** until fixed. Other cards keep working.

## 6. `config.yml` (sketch)

```yaml
version: 1
id_prefix: TL
statuses: [todo, queue, in-progress, waiting, blocked, review, done, cancelled]
done_statuses: [done, cancelled]
priorities: [critical, high, medium, low]
boards:
  - id: main
    path: .tasklode/boards/main
fields:
  status: task_status          # mapping for adopted notes
rules:
  - name: proof-before-done
    when: { to: done, actor_kind: agent }
    require: { section: "Proof of work" }
  - name: humans-close-security
    when: { to: done, tags_any: [security] }
    allow: { actor_kind: human }
git:
  mode: commit                 # off | commit | auto
  fetch_interval: 30s
  batch_window: 15s
```

## 7. `users.yml` (sketch)

```yaml
users:
  - id: "@filip"
    kind: human
    role: owner
  - id: "@coder-bot"
    kind: agent
    role: contributor
  - id: "@review-bot"
    kind: agent
    role: contributor
```

Credentials (tokens) are **never** stored here; in server mode they map to these ids from outside the repository.

## 8. Open questions

- ID allocation when two offline clones create tasks at the same time (per-user ranges? hash suffix? renumber on conflict?).
- Archive: move files to `archive/` or keep them in place with a done status?
- How much of OKF frontmatter to require (`description`, `timestamp`/`generated`) when adopting OKF vaults.

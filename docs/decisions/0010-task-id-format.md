# 0010 — Use prefixed task IDs

- Date: 2026-12-11 · Status: accepted

The display choice is amended by [decision 0013](0013-personal-task-id-display.md).

**Decision.** The canonical ID is `<id_prefix>-<number>`, for example `TL-3`. Use it in task files, file names, the API, card URLs, git commit messages, pull request text, and CLI output. Set `id_prefix` per repository. The board and table display the short form `#3`. CLI arguments accept the number, the short form, or the full ID with a case-insensitive prefix. [Decision 0007](0007-ids-archive-okf-fields.md) still governs number allocation.

**Why.** GitHub and GitLab auto-link `#N` in commit messages and pull request text to issues. Distinct repository prefixes keep task IDs unique across repositories and easy to find with grep.

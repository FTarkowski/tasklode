# 0001 — Markdown files are the only source of truth

- Date: 2026-12-10 · Status: accepted

**Context.** Agents work best with plain files; boards in web apps create a second source of truth.

**Decision.** Each task is one Markdown file with YAML frontmatter. Configuration (`config.yml`, `users.yml`) is YAML. Any index or cache is derived and rebuildable from the files.

**Consequences.** Tasks remain readable without Tasklode; format-preserving writes become a core requirement; large boards need an incremental index.

**Alternatives.** A single YAML/JSON file per board (hard to merge, hard to read); a database with export (two sources of truth).

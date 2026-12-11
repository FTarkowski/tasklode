# 0011 — Files stay in place

**Status.** Accepted.

**Context.** People already organize their notes and tasks in repository folders. Their links and Git history depend on those paths.

**Decision.** Tasklode reads and edits task files in their existing folders. Setting up a board never copies or moves those files. Board paths are relative to the repository root, contain no `..` components, and resolve inside the repository.

Only Markdown files with a top-level `type: task` declaration are treated as tasks. Ordinary notes in a board folder are ignored. Broken tasks still appear with diagnostics and can be fixed in place.

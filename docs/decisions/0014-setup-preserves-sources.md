# 0014 — Setup preserves source files

**Status.** Proposed.

**Context.** [Decision 0011](0011-files-stay-in-place.md) keeps existing task files in place. First-run setup also needs to produce a working board from collection files and ordinary notes while keeping the source task content intact.

**Decision.** The setup wizard imports task lists into new Markdown files. When the source is a folder of notes, the wizard previews adoption and writes the adopted notes to a new folder. The wizard can prepend a migration comment to a collection file. It records the files, folders, prior config, and migration header so the user can undo setup. Existing Tasklode files can be configured in place. Use `init --board FOLDER` and `adopt FOLDER` to work with notes in their original folder.

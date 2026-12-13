# 0014 — Setup preserves source files

**Status.** Proposed.

**Context.** [Decision 0011](0011-files-stay-in-place.md) keeps existing task files in place. First-run setup also needs to produce a working board from collection files and ordinary notes without changing the source.

**Decision.** The setup wizard imports task lists into new Markdown files. When the source is a folder of notes, the wizard previews adoption and writes the adopted notes to a new folder. It records the files, folders, and prior config so the user can undo setup. Use `init --board FOLDER` and `adopt FOLDER` to work with notes in their original folder.

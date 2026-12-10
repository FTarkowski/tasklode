# 0007 — Sequential IDs, archive in place, no extra OKF fields

- Date: 2026-12-10 · Status: accepted

**Decision.**
1. New task IDs take the next free number. Duplicate IDs from offline clones are detected and shown as invalid files; the fix is renumbering one task.
2. Archiving sets `archived: true`; the file is never moved.
3. Only the fields required by the task format are required. OKF fields such as `description` or `timestamp` are preserved, not required.

**Why.** Short, readable IDs matter more than avoiding a rare collision that is detected anyway. Moving files breaks `related` paths and file history. Requiring OKF fields would make adopting existing notes harder for no gain on the board.

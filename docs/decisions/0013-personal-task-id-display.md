# 0013 — Personal task ID display in Board and Table

**Decision.** Board cards and Table rows default to the short form `#42`. A member can choose the full form `TL-42` for both views through `task_id_display`. Task files, links, API responses, CLI output, and copy actions continue to use the canonical ID from [decision 0010](0010-task-id-format.md).

**Why.** Short IDs keep dense views compact. The full form identifies the prefix at a glance when a board contains tasks with different prefixes.

# 0005 — Task status lives in `task_status`

- Date: 2026-12-10 · Status: accepted

**Decision.** The column of a task is stored in `task_status`. The field name is configurable for adopted notes.

**Why.** In OKF-style knowledge bases `status` describes the document lifecycle (draft/stable/deprecated). Separate fields let tasks live inside such vaults without breaking their conventions.

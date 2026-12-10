# 0004 — Interactive board from the MVP; git automation in v1

- Date: 2026-12-10 · Status: accepted

**Decision.** The MVP already writes files: drag and drop, editing titles/descriptions/tags/assignees, creating and archiving tasks, live reload of external edits. Git in the MVP is visible (status panel) with a manual Commit button. Batched auto-commit, background fetch, safe pull and push modes come in v1.

**Why.** A read-only board does not solve the problem. Git automation is the riskiest part and should be built on top of a stable writer.

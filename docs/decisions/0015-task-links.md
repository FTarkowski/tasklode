# 0015 — Store task links on their owning task

- Status: proposed

**Decision.** Store hard prerequisites in `blocked_by` on the dependent task and suggested successors in `next_steps` on the task making the suggestion. Resolve full IDs across configured boards, including the archive. Compute both reverse directions from the task files. Each prerequisite must be in a done column for the task to be ready. The shared `respect_blocked_by` setting defaults to skipping blocked tasks in the CLI queue.

**Why.** Each link has one source of truth. Ordered lists keep prerequisites readable and give Board arrows a stable order. Suggested successors convey intent without affecting eligibility for the queue.

**Writes.** Use the line editor and version-checked file replacement. Insertion prepares both edits from the same scan and rolls back the first write if the second fails. A process exit between replacements can leave a partial insertion. Rollback uses a version check to preserve edits made by another writer.

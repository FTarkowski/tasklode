# 0002 — Git is the database and the audit log

- Date: 2026-12-10 · Status: accepted

**Context.** Teams of humans and agents need history, attribution, revert and review.

**Decision.** Tasklode reads and writes a git working copy. History comes from git. Writes are expressed as operations (e.g. "move TL-42 to done") applied on the latest state; pulls are fast-forward only; nothing is merged or rebased silently. Server mode (later) uses a dedicated clone, not a separate database.

**Consequences.** Sync is near-real-time, not live. Push needs usable credentials. Commit authorship must map to Tasklode users.

**Alternatives.** SQLite or a CRDT store with optional git export (what several competitors do).

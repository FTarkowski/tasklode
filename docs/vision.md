# Vision

> Status: draft, December 2026. Describes intent, not shipped behaviour.

## One sentence

**Tasklode is a git-native kanban board for humans and AI agents: tasks are Markdown files in your repository, every change is recorded in git, and the board, CLI and MCP server are just different windows onto the same files.**

## The problem

- AI agents are best at reading and writing plain files and using git. Ticket systems hide tasks behind web apps, databases and APIs.
- Humans still need a board: columns, drag and drop, who is doing what, what is blocked.
- Today you pick one:
  - **tasks in files** (great for agents, hard to see and to manage visually), or
  - **tasks in a web app with a database** (nice board, but a second source of truth that drifts away from the repository and the docs around it).

## The idea

Keep the files as the **only** source of truth and put a live, interactive board on top of them.

- Moving a card, renaming it, assigning `@coder-bot` — the file on disk changes immediately.
- An agent or a person edits the file in an editor — the board updates by itself.
- Git provides history, authorship, revert and review for free.

## Principles

1. **Files first.** One Markdown file per task, readable without Tasklode. If Tasklode disappears tomorrow, your tasks are still plain notes.
2. **Git is the database.** No hidden database is required. Any index or cache must be rebuildable from the files.
3. **Do not own the format.** Unknown frontmatter fields and the body are preserved byte-for-byte when Tasklode edits a task. Tasklode can adopt existing notes (Obsidian, OKF) instead of forcing its own layout.
4. **Humans and agents are both users.** Every change has an author — a person or a specific agent — and the tool can enforce rules about who may do what.
5. **Rules in the tool, not in the prompt.** Guardrails for agents are enforced by Tasklode (API, MCP, CLI), not by asking the model nicely.
6. **Local first, server optional.** Works on a laptop with a local clone; a self-hosted server mode comes later and is still backed by a git clone.
7. **Safe by default.** Local web UI listens on localhost only, validates `Host`/`Origin`, renders Markdown safely and treats task content as untrusted data.

## Who it is for

| User | What they need |
|---|---|
| Solo developer / DevOps working with coding agents | A board over the repo they already have, zero setup, works with popular coding agents out of the box |
| Small team plus a fleet of agents | Shared board, per-agent identity, history of who changed what, approval gates |
| Consultant working for several clients | Separate boards per client, simple export of status |
| Knowledge-base users (Obsidian, OKF) | Tasks that live next to their notes and link to them |

## Strengths

- **Plain Markdown + frontmatter**: works with Obsidian, any editor, grep, and every LLM.
- **Git-native history and audit**: who moved a card and when, per human or agent.
- **Operation-based writes**: changes are applied as intents ("move TL-42 to done") on top of the latest state, so concurrent edits rarely conflict.
- **Agent guardrails**: e.g. "an agent cannot move a card to `done` without a proof of work".
- **Single binary** (Rust) with the web UI embedded.

## Non-goals (for now)

- Replacing full project-management suites (sprints, story points, Gantt charts).
- Real-time collaborative text editing inside a card (Google Docs style).
- Hosting a SaaS. Tasklode is self-hosted only.
- Managing code reviews or CI — that stays in GitHub/GitLab.

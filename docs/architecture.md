# Architecture

> Status: draft. Component names and crates are proposals to be validated during the MVP.

## 1. Big picture

```mermaid
flowchart TB
    subgraph Repo["Git repository (source of truth)"]
        F[".tasklode/config.yml<br/>.tasklode/users.yml<br/>.tasklode/preferences/*.yml<br/>boards/**/*.md"]
    end

    subgraph Binary["tasklode (single Rust binary)"]
        Core["core<br/>task model · parser · writer · rules"]
        Changes["file metadata<br/>board fingerprint"]
        Git["git layer<br/>status · manual commit"]
        Ops["operation queue<br/>move · edit · assign · note"]
        HTTP["HTTP server<br/>REST + long polling"]
        CLI["CLI"]
        MCP["MCP server<br/>(stdio, later HTTP)"]
        UI["embedded web UI<br/>React + TypeScript"]
    end

    Human(("Human<br/>browser")) --> UI --> HTTP
    Agent(("AI agent")) --> MCP
    Shell(("Terminal / scripts")) --> CLI
    HTTP --> Ops
    MCP --> Ops
    CLI --> Ops
    Ops --> Core --> F
    F --> Changes --> HTTP
    Core --> HTTP
    Git <--> F
```

In the MVP, the HTTP server and the [command line](cli.md) call the same core operations directly. The core parses task files, validates the requested changes and writes through the line editor. The shared operation queue is planned for v1.

`POST /api/boards/{board}/tasks/{id}/notes` takes a task version, one line of text, and an optional author from `users.yml`. The core inserts the note into the existing Markdown body, updates `updated`, and writes only if the task version still matches. The CLI uses the same operation.

### Identity and preferences

`GET /api/me?browser=@member` returns `{user, source}`. The server compares `git config user.email` from the repository root with member emails in `users.yml`. A unique Git match takes precedence over the optional browser selection. When neither matches, both fields are null.

After resolving the member, the web app reads `GET /api/me/preferences`. It batches preference changes and sends them to `PUT /api/me/preferences`, merging only the supplied keys and board entries. Both endpoints take the same optional `browser` query parameter and can check the resolved member against an expected `user`. Writes use the shared writer lock, line editor and an atomic replacement. The files are committed with the repository. Keeping one file per member avoids conflicts between different members. The browser stores preferences locally when there is no member and caches theme and mode for first paint.

The web app sends the current member as the optional `as` query parameter on task mutations. The server checks it against `users.yml` using the same validation as the CLI's `--as` before updating attribution or choosing a note author. These are local identities used for attribution.

## 2. Write path (one operation)

```mermaid
sequenceDiagram
    participant U as User / agent
    participant O as Operation queue
    participant R as Rules
    participant W as Writer
    participant FS as File
    participant G as Git

    U->>O: move TL-42 → done (actor @coder-bot)
    O->>R: check transition, permissions, required sections
    alt rule violated
        R-->>U: rejected + reason
    else allowed
        O->>W: apply on the latest file version
        W->>FS: atomic write (only task_status + updated)
        W-->>U: ok (new version)
        Note over G: MVP: user clicks "Commit"<br/>v1: batched auto-commit
        W->>G: stage file (v1: commit "TL-42 in-progress→done (@coder-bot)")
    end
```

## 3. Read path (external edit)

```mermaid
sequenceDiagram
    participant E as Editor / agent / git pull
    participant FS as Files
    participant S as HTTP server
    participant B as Browser

    E->>FS: modify TL-7.md
    B->>S: GET /api/changes?since=fingerprint
    S->>FS: scan file paths, sizes, and modification times
    S-->>B: current fingerprint
    B->>S: GET board and open task when fingerprint changes
    S->>FS: read current config, users, and task files
    S-->>B: current board, invalid-file diagnostics, and card details
```

The scan runs off the async executor and covers `.tasklode/` and configured board folders. It skips atomic-write temporary files. With an unchanged fingerprint, the server checks every 500 ms for up to 25 seconds. The browser polls only while visible and defers board reloads during drags and writes. The Git indicator refreshes on each completed poll, including when only Git metadata changes.

`GET /api/boards` returns the project label as `project_name` and the list of board IDs and paths as `boards`.

## 4. Local Git status and manual commits

`GET /api/git?board=ID` resolves the board folder’s Git working tree and returns its branch, ahead/behind counts from the locally known upstream, changed files, and last commit. With no board ID it uses the configured default or first board. The status includes `.tasklode/` settings when they share the board’s repository. `GET /api/git/repositories` returns the status of the root repository and each nested working tree with boards, grouped by the repository path relative to the Tasklode root. Missing Git and a root outside a Git working tree have their own messages.

`POST /api/git/commit` takes a message and the same optional `board` query parameter. Settings uses the `repository` query parameter to commit the board and settings changes in a single working tree. Setup undo manifests are excluded from both scopes. Commits share the server writer lock with task edits and refuse commits when any paths are unmerged or when paths outside the selected scope are staged. It stages and commits changes in scope using literal paths and Git's `--only` option. It returns 409 when there is nothing to commit and 403 on a read-only server. Git commands run without a shell. Remote operations are reserved for v1.

### Git synchronisation (v1)

```mermaid
flowchart LR
    T["timer (30 s)"] --> Fe["git fetch"]
    Fe --> S{"behind remote?"}
    S -- no --> Done["show: up to date"]
    S -- yes --> L{"local changes in board files?"}
    L -- no --> FF["fast-forward only"] --> Rel["reload + notify UI"]
    L -- yes --> Ban["banner: remote changes, pull when ready"]

    Op["new operation"] --> Pre["fetch + fast-forward if clean"] --> Ap["apply operation"] --> Bc["batch window 15 s"] --> Cm["commit"] --> Pu{"push mode = auto?"}
    Pu -- yes --> P["push"] --> Rej{"rejected?"}
    Rej -- yes --> Re["fetch, re-apply operations on new HEAD, retry"]
    Pu -- no --> Wait["shown as 'unpushed'"]
```

Rules:
- Never merge or rebase silently. Only fast-forward.
- Operations, not text diffs, are replayed after a rejected push. A real conflict (two people renamed the same card) is shown in the UI for a decision.
- Push needs credentials the process can use (ssh-agent or a scoped HTTPS token). Without them, the mode falls back to `commit`.

## 5. Proposed code layout (Rust workspace)

```
crates/
  tasklode-core/     # task model, frontmatter parser/writer, rules, config, users
  tasklode-git/      # git status, commit, fetch, fast-forward
  tasklode-server/   # HTTP API, long polling, embedded UI assets
  tasklode-mcp/      # MCP server (official Rust SDK `rmcp`)
  tasklode-cli/      # binary `tasklode` (serve, list, show, new, move, edit, archive, validate)
web/                 # React + TypeScript UI (Vite), built into the binary
docs/
```

Candidate libraries (to evaluate, not decided): `axum` (HTTP), `notify` (file watching), `gix` or `git2` (git), a format-preserving YAML editor for frontmatter, `dnd-kit` (drag and drop in React).

## 6. Security model (summary)

| Threat | Mitigation |
|---|---|
| Another website calls the local API (DNS rebinding, CSRF) | bind to `127.0.0.1`, validate `Host` and `Origin`, per-session token for writes |
| Script injection, MIME sniffing, referrer leaks, and framing | every response sets Content Security Policy, `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, and `X-Frame-Options: DENY` |
| Malicious Markdown (XSS) | sanitised rendering, no raw HTML by default |
| Path traversal via `related` links | resolve paths and allow only inside the repository |
| Opening a task in the default app | POST resolves the active task ID through the board and requires a Markdown target inside the repository |
| Prompt injection through task text | task content is data; rules are evaluated by the backend, never by the model |
| Agent bypasses rules by writing files directly | out of scope locally (documented); in server mode agents get API/MCP access only |
| Leaked agent token (server mode) | per-agent tokens with scopes, expiry and revocation; tokens never in the repo |

The Content Security Policy allows scripts from the same origin. The theme script loads from `/theme.js` in the document head before the first paint. Inline CSS is allowed in `style-src` because the drag-and-drop library inserts a style element at runtime.

### Network access

The installed board serves its own scripts, styles and icons and uses system fonts. The browser sends task edits, preferences and live reload requests to the same local server on `127.0.0.1`. The CLI checks for the background service with a local `HEAD /api/repositories` request. Tasklode sends no telemetry or crash reports.

- **Member avatars** are off by default. Check `show_avatars` in `.tasklode/preferences/<id>.yml` before opening a new clone. A saved `true` enables automatic image requests on Board, Table and Members. Without a current member, the browser remembers the setting locally. Turn it off in **Settings → Appearance → Show member avatars**.
- For each GitHub avatar, the browser requests `https://github.com/<username>.png?size=40` and may follow a redirect to `avatars.githubusercontent.com`. GitHub sees the requested username, client IP and normal browser headers. The browser omits the board URL as a referrer. GitLab-only profiles use initials.
- **External links** open documentation on GitHub, profiles on GitHub or GitLab, or destinations specified in task Markdown. The preview skips raw HTML and images. The server sends `Referrer-Policy: no-referrer` and asks browsers to skip speculative DNS lookups for links with `X-DNS-Prefetch-Control: off`. Browser support varies.
- **Installation and updates** use [GitHub Releases](cli.md#update-tasklode) on demand. The board and login service never check for updates.

Tasklode reads local Git history and status and makes local commits on request. It runs no fetch, pull or push. Git hooks, filters and applications you open files with can have their own network behavior.

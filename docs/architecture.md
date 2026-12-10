# Architecture

> Status: draft. Component names and crates are proposals to be validated during the MVP.

## 1. Big picture

```mermaid
flowchart TB
    subgraph Repo["Git repository (source of truth)"]
        F[".tasklode/config.yml<br/>.tasklode/users.yml<br/>boards/**/*.md"]
    end

    subgraph Binary["tasklode (single Rust binary)"]
        Core["core<br/>task model · parser · writer · rules"]
        Watch["watcher<br/>file events → reload"]
        Git["git layer<br/>status · commit · fetch · pull"]
        Ops["operation queue<br/>move · edit · assign · note"]
        HTTP["HTTP server<br/>REST + live events (SSE)"]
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
    F --> Watch --> Core
    Core --> HTTP
    Git <--> F
    Git <--> Remote[("Remote<br/>GitHub / GitLab")]
```

Every interface (web UI, CLI, MCP) is a thin layer over the same **operation queue**. Nothing writes files except the core writer.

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
    participant Wt as Watcher
    participant C as Core index
    participant B as Browser

    E->>FS: modify TL-7.md
    FS-->>Wt: events (debounced)
    Wt->>C: re-parse changed files
    C-->>B: SSE "task changed" (or "invalid file" diagnostic)
    Note over Wt,C: periodic full rescan catches missed events
```

## 4. Git synchronisation (v1)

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
  tasklode-server/   # HTTP API, SSE, embedded UI assets
  tasklode-mcp/      # MCP server (official Rust SDK `rmcp`)
  tasklode-cli/      # binary `tasklode` (serve, list, move, edit, mcp)
web/                 # React + TypeScript UI (Vite), built into the binary
docs/
```

Candidate libraries (to evaluate, not decided): `axum` (HTTP), `notify` (file watching), `gix` or `git2` (git), a format-preserving YAML editor for frontmatter, `dnd-kit` (drag and drop in React).

## 6. Security model (summary)

| Threat | Mitigation |
|---|---|
| Another website calls the local API (DNS rebinding, CSRF) | bind to `127.0.0.1`, validate `Host` and `Origin`, per-session token for writes |
| Malicious Markdown (XSS) | sanitised rendering, no raw HTML by default |
| Path traversal via `related` links | resolve paths and allow only inside the repository |
| Prompt injection through task text | task content is data; rules are evaluated by the backend, never by the model |
| Agent bypasses rules by writing files directly | out of scope locally (documented); in server mode agents get API/MCP access only |
| Leaked agent token (server mode) | per-agent tokens with scopes, expiry and revocation; tokens never in the repo |

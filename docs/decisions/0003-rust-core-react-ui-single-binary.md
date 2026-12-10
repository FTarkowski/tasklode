# 0003 — Rust core, React + TypeScript UI, single binary

- Date: 2026-12-10 · Status: accepted

**Decision.** Core, CLI, git layer, HTTP server and MCP server (official Rust SDK `rmcp`) in Rust. Web UI in React + TypeScript, built and embedded into the binary.

**Why.** One self-contained binary to distribute; performance for watching and indexing many files; memory safety; strong ecosystem for git and HTTP. TypeScript catches UI errors at build time; React has mature drag-and-drop libraries.

**Trade-offs.** Two languages and two toolchains; slower iteration than a TypeScript-only stack.

**Alternatives.** TypeScript only (Node/Bun) — faster start, heavier distribution. Go — single binary, weaker UI story.

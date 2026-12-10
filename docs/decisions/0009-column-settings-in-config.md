# 0009 — Column settings live in config.yml

- Date: 2026-12-10 · Status: accepted

**Decision.** A status in `config.yml` is either its id or a mapping with `id` and optional `name`, `color` and `description`. The web UI edits these settings and writes them back to `config.yml` (only the `statuses` key). Colors are palette names (`gray`, `blue`, `green`, `yellow`, `orange`, `red`, `pink`, `purple`) or any `#rrggbb` value.

**Why.** Column names and colors are part of the board, so every clone, agent and teammate should see the same ones, and changes should be reviewable in git. Separate `id` and `name` let a column be renamed without rewriting task files. Palette names adapt to each theme (dark and light); a hex value is there for exact brand colors when needed.

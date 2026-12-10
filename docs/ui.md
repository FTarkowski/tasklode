# User interface

> Status: draft. Principles first; exact values may be tuned while building the MVP.

## 1. Principles

The board should feel like a calm, dense tool, not a dashboard.

- **Compact.** Many cards fit on one screen. A card is a small block: ID, title and a few quiet details. No large padding, no oversized badges, no empty decoration.
- **Minimal.** Few colors, thin borders, no shadows or gradients. Color carries meaning (status, priority, overdue), never decoration.
- **Clear.** One font, two or three text sizes, consistent alignment. Everything important is readable at a glance; details live in the card editor.
- **Columns.** Full-height columns of equal width with a header: status dot, name, card count, actions. The board scrolls horizontally; columns do not stretch to fill wide screens.
- **Keyboard and accessibility.** Visible focus, semantic HTML, WCAG AA contrast in every theme.

### Card layout

```
┌───────────────────────────────┐
│ ● TL-42            ▲ high     │  ← status dot, ID, priority (small, muted)
│ Alert when the backup is old  │  ← title, the only prominent text
│ @coder-bot · backups · Dec 20 │  ← optional line: assignees, tags, due date
└───────────────────────────────┘
```

Rows without data are omitted, so a card with only a title is two lines high.

## 2. Themes

Every theme has a dark and a light variant. The default follows the system setting (`prefers-color-scheme`); the user's choice is stored in the browser.

| Theme | Variants | Character |
|---|---|---|
| **Tasklode** (default) | Tasklode Dark, Tasklode Light | neutral graphite greys without a blue tint, green accent |
| **GitHub** | GitHub Dark, GitHub Light | colors of GitHub's Primer design system, blue accent |

Themes are sets of CSS custom properties; components use only the variables, never raw colors. Adding a theme means adding one block of variables.

### Tokens

| Token | Tasklode Dark | Tasklode Light | GitHub Dark | GitHub Light |
|---|---|---|---|---|
| `--bg` (page) | `#141517` | `#ffffff` | `#010409` | `#f6f8fa` |
| `--column` | `#1a1b1e` | `#f6f6f7` | `#0d1117` | `#ffffff` |
| `--card` | `#202125` | `#ffffff` | `#151b23` | `#ffffff` |
| `--border` | `#2e3034` | `#e3e4e8` | `#3d444d` | `#d1d9e0` |
| `--text` | `#f2f2f3` | `#1b1c1f` | `#f0f6fc` | `#1f2328` |
| `--muted` | `#9b9ca3` | `#62646b` | `#9198a1` | `#59636e` |
| `--accent` | `#3fb950` | `#1a7f37` | `#4493f8` | `#0969da` |
| `--danger` | `#f85149` | `#cf222e` | `#f85149` | `#d1242f` |
| `--warning` | `#d29922` | `#9a6700` | `#d29922` | `#9a6700` |

Font: system UI stack (`system-ui, -apple-system, "Segoe UI", sans-serif`), 14 px base, 12 px for secondary text.

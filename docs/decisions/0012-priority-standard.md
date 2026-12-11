# 0012 — Standard priority levels, colors and motion

**Status.** Accepted.

**Decision.** Use four standard priority levels in descending order. Each has a triangle and a visible label.

| Priority | When to use it | Default appearance |
|---|---|---|
| `critical` | Production is down, data is being lost or a security issue requires immediate action. Stop other work. | Red signals danger. The triangle animates. |
| `high` | The current goal needs this work soon. | Yellow calls for attention. The triangle animates. |
| `medium` | Normal planned work. This is the default choice. | Blue identifies routine work. The triangle stays still. |
| `low` | Nice to have. | Gray keeps optional work visually quiet. The triangle stays still. |

Attention is scarce. Reserve motion by default for work that calls for urgent action. Animation respects reduced-motion settings. Repositories can customize priority colors and animation in `config.yml`.

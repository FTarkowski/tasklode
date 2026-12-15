# Token benchmark

One task-management loop on 50, 200, and 1,000 synthetic tasks, measured with
`tasklode 0.0.7`. Each pair of workspaces uses the same invented IDs, titles,
priorities, statuses, descriptions, acceptance criteria, and notes. The
fixture uses seed 42 and has one open `critical` task. Open means `todo` in
both layouts.

## Method

- **TODO.md (naive).** Read the whole file to find the highest-priority open task and
  reuse that read for its details. Before each status edit, model a full file
  re-read. Count the removed and added status lines, including their line
  endings, as the write payload. The status field is edited in place.
- **TODO.md (targeted).** Emulate a line-numbered grep that returns the
  `Priority: high` and `Priority: critical` lines immediately followed by
  `Status: todo`. Count the full search output, including line numbers and
  newlines. Read the chosen task from its heading up to the next heading or
  end of file. For each status change, count the old and new lines (including
  their line endings) and re-read that task's section to confirm the edit.
- **Tasklode.** Read the actual stdout bytes of `tasklode next --fields id`,
  `tasklode show ID`, `tasklode move ID --status in-progress`, and
  `tasklode move ID --status done`. For each move, count the command text as
  the write payload, excluding the trailing newline. The script checks the
  selected ID, the saved statuses, and the task body after both moves.
- **Accounting.** Reads and writes are UTF-8 bytes at the tool boundary.
  Totals add both directions. Estimated tokens are total bytes divided by 4,
  with no tokenizer. Setup, validation, read-only command text, disk I/O, and
  the work on the task itself are outside the measurement. The estimate
  depends on task length and tool behavior.

## Results

Ratios use targeted TODO.md as the baseline (1.00×).

| Tasks | Naive / targeted | Tasklode / targeted | Naive (B) | Targeted (B) | Tasklode (B) | Naive est. tokens | Targeted est. tokens | Tasklode est. tokens |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 50 | 42.64× | 0.50× | 72,355 | 1,697 | 853 | 18,088.75 | 424.25 | 213.25 |
| 200 | 121.72× | 0.36× | 289,807 | 2,381 | 868 | 72,451.75 | 595.25 | 217.00 |
| 1,000 | 248.77× | 0.15× | 1,451,344 | 5,834 | 879 | 362,836.00 | 1,458.50 | 219.75 |

| Tasks | Step | Naive read / write (B) | Targeted read / write (B) | Tasklode read / write (B) |
| ---: | --- | ---: | ---: | ---: |
| 50 | Find | 24,094 / 0 | 193 / 0 | 10 / 0 |
| 50 | Read | 0 / 0 | 477 / 0 | 702 / 0 |
| 50 | Mark in progress | 24,094 / 33 | 484 / 33 | 34 / 40 |
| 50 | Mark done | 24,101 / 33 | 477 / 33 | 34 / 33 |
| 200 | Find | 96,578 / 0 | 853 / 0 | 11 / 0 |
| 200 | Read | 0 / 0 | 485 / 0 | 712 / 0 |
| 200 | Mark in progress | 96,578 / 33 | 492 / 33 | 35 / 41 |
| 200 | Mark done | 96,585 / 33 | 485 / 33 | 35 / 34 |
| 1,000 | Find | 483,757 / 0 | 4,297 / 0 | 12 / 0 |
| 1,000 | Read | 0 / 0 | 488 / 0 | 718 / 0 |
| 1,000 | Mark in progress | 483,757 / 33 | 495 / 33 | 36 / 42 |
| 1,000 | Mark done | 483,764 / 33 | 488 / 33 | 36 / 35 |

## What this does not measure

The estimate excludes tool-call overhead, the size of instructions and skills,
and reasoning tokens.

## What else Tasklode gives

One file per task keeps parallel edits to distinct tasks in separate files.
Stable task IDs survive title changes. Validation checks task files and links.

## Rerun

From the repository root, with Python 3.9 or later and a current Tasklode
build in `target/release` or `target/debug`:

```sh
python3 scripts/token-benchmark.py
```

The script prefers the release binary when both exist. It creates and
validates the fixtures in temporary directories, then regenerates the token
results above.
Results can vary with the CLI version and output format.

## Real agent sessions

`python3 scripts/agent-benchmark.py --runs 3` runs each layout in a fresh
repository with 200 synthetic tasks. The request is identical apart from
where to find the tasks. Each run also measures “Reply with the word ok.”
in an empty repository. The script records usage from the final completion
event and checks whether the initially open critical task ends in `done`.
The final file verifies the saved status. The intermediate transition and
the wording of the note are outside that check.

`agent-benchmark.json` contains per-run counts and paired differences from
baseline. `agent-benchmark.md` reports medians of available counts and
differences. Add `--dry-run` to print the commands.

**Pending measurement.** Replace this table with the script's output after
running real sessions.

| Variant | Final status done | Input (raw / above baseline) | Cached input | Output | Reasoning output |
| --- | ---: | ---: | ---: | ---: | ---: |
| Baseline | — | — | — | — | — |
| TODO.md | — | — | — | — | — |
| Tasklode | — | — | — | — | — |

## Git conflicts

`python3 scripts/conflict-benchmark.py` starts each worker branch from the
same snapshot of 200 synthetic tasks. Each worker changes a distinct task
from `in-progress` to `done` and appends one note. TODO.md entries are edited
in place. Tasklode uses `move` and `edit`. Branches merge into `main` in order
with plain `git merge`. Any conflicted merge is counted and aborted before
the next attempt.

The first eight TODO.md entries start in progress so the adjacent selection
can take the first K consecutive entries. The random selection samples
in-progress tasks with seed 42. Both layouts use the same IDs and merge order.

| Selection | K | TODO.md attempted / conflicts | Tasklode attempted / conflicts |
| --- | ---: | ---: | ---: |
| Adjacent | 2 | 2 / 0 | 2 / 0 |
| Adjacent | 4 | 4 / 0 | 4 / 0 |
| Adjacent | 8 | 8 / 0 | 8 / 0 |
| Seeded random | 2 | 2 / 0 | 2 / 0 |
| Seeded random | 4 | 4 / 0 | 4 / 0 |
| Seeded random | 8 | 8 / 0 | 8 / 0 |

Measured with Git 2.56.1 and Tasklode 0.0.7. Even consecutive entries in this
TODO.md have multiple lines between their edited fields. The trial observed
zero conflicts in both layouts and covers edits to distinct tasks only.

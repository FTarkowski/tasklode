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

One file per task keeps parallel edits to different tasks in separate files,
reducing Git conflicts. Stable task IDs survive title changes. Validation
checks task files and their links.

## Rerun

From the repository root, with Python 3.9 or later and a current Tasklode
build in `target/release` or `target/debug`:

```sh
python3 scripts/token-benchmark.py
```

The script prefers the release binary when both exist. It creates and
validates the fixtures in temporary directories, then regenerates this report.
Results can vary with the CLI version and output format.

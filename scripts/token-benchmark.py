#!/usr/bin/env python3
"""Measure the text exchanged during one task workflow on synthetic data."""

import json
from pathlib import Path
import random
import re
import subprocess
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
SEED = 42
SIZES = (50, 200, 1000)
STEPS = ("Find", "Read", "Mark in progress", "Mark done")


def run(binary, cwd, *args):
    return subprocess.run([binary, *args], cwd=cwd, check=True, stdout=subprocess.PIPE).stdout


def benchmark(binary, directory, size):
    markdown = directory / "markdown"
    board = directory / "board"
    markdown.mkdir(parents=True)
    board.mkdir()
    run(binary, board, "init")
    cards = board / ".tasklode/boards/main"
    rng = random.Random(SEED)
    sections = {"invoice exporter": [], "catalog importer": [], "delivery scheduler": []}

    for number in range(1, size + 1):
        task_id = f"TL-{number}"
        component = rng.choice(tuple(sections))
        symptom = rng.choice(("empty input", "duplicate entries", "missing dates", "UTF-8 names"))
        title = f"Handle {symptom} in the {component} (case {number})"
        status = rng.choice(("todo", "todo", "todo", "in-progress", "done"))
        priority = rng.choice(("high", "medium", "low"))
        if number == size:
            status, priority = "todo", "critical"
        body = (
            f"The {component} produces an incomplete report when it encounters {symptom}. "
            f"Reproduce the behavior with fixture {number} and keep the summary readable.\n\n"
            "**Acceptance criteria**\n\n"
            "- Cover the reported case in the fixture checks.\n"
            "- Confirm that a standard run still exports the same records.\n\n"
            "**Notes**\n\n"
            f"- The sample for case {number} contains invented records and can be reset locally.\n"
        )
        status_line = f"Status: {status}\n"
        sections[component].append(f"### {task_id} {title}\n\nPriority: {priority}\n{status_line}\n{body}")
        frontmatter = (
            f"---\ntype: task\nid: {task_id}\ntitle: {json.dumps(title)}\n"
            f"task_status: {status}\npriority: {priority}\nrank: '{number:06d}'\n"
            "created: 2026-01-01\n---\n\n"
        )
        card = cards / f"{task_id}-case-{number}.md"
        card.write_bytes((frontmatter + body).encode("utf-8"))

    todo = markdown / "TODO.md"
    # Group by workstream so status changes replace one metadata line in place.
    backlog = "# Work backlog\n\n" + "\n".join(
        f"## {component.capitalize()}\n\n" + "\n".join(entries)
        for component, entries in sections.items()
    )
    todo.write_bytes(backlog.encode("utf-8"))
    validation = run(binary, board, "validate")
    assert validation.strip() == f"ok: {size} tasks in 1 boards".encode(), validation

    content = todo.read_bytes()
    candidates = re.findall(rb"^### (TL-\d+) [^\n]+\n\nPriority: (\w+)\nStatus: todo$", content, re.M)
    priorities = (b"critical", b"high", b"medium", b"low")
    markdown_id, _ = min(candidates, key=lambda match: (
        priorities.index(match[1]), int(match[0].removeprefix(b"TL-"))
    ))
    naive_io = [(len(content), 0), (0, 0)]
    # shortcut: fixed fixture layout, parse Markdown if task sections allow nested headings.
    lines = content.splitlines(keepends=True)
    matches = [
        (index, line)
        for index, (line, status) in enumerate(zip(lines, lines[1:]))
        if re.fullmatch(rb"Priority: (critical|high)\n", line) and status == b"Status: todo\n"
    ]
    search_output = b"".join(f"{index + 1}:".encode() + line for index, line in matches)
    (critical_index,) = (index for index, line in matches if line == b"Priority: critical\n")
    start = critical_index - 2
    end = next((index for index in range(start + 1, len(lines))
                if lines[index].startswith(b"#")), len(lines))
    entry = b"".join(lines[start:end])
    assert entry.startswith(b"### " + markdown_id + b" ")
    assert body.encode("utf-8") in entry
    targeted_io = [(len(search_output), 0), (len(entry), 0)]
    selection = run(binary, board, "next", "--fields", "id")
    selected_id = selection.decode("utf-8").strip().removeprefix("id: ")
    assert selected_id == task_id == markdown_id.decode("utf-8"), selection
    details = run(binary, board, "show", selected_id)
    assert body.encode("utf-8") in details, details
    board_io = [(len(selection), 0), (len(details), 0)]

    for new_status in ("in-progress", "done"):
        content = todo.read_bytes()
        old = status_line.encode("utf-8")
        status_line = f"Status: {new_status}\n"
        new = status_line.encode("utf-8")
        assert entry.count(old) == content.count(entry) == 1
        edited = entry.replace(old, new, 1)
        todo.write_bytes(content.replace(entry, edited, 1))
        saved = b"".join(todo.read_bytes().splitlines(keepends=True)[start:end])
        assert saved == edited
        entry = saved
        # shortcut: counts changed lines only, add framing to model a specific editor.
        write_bytes = len(old) + len(new)
        naive_io.append((len(content), write_bytes))
        targeted_io.append((len(saved), write_bytes))

        args = ("move", selected_id, "--status", new_status)
        confirmation = run(binary, board, *args)
        board_io.append((len(confirmation), len(" ".join(("tasklode", *args)).encode("utf-8"))))
        metadata, saved_body = card.read_bytes().split(b"\n---\n\n", 1)
        assert f"task_status: {new_status}".encode() in metadata.splitlines()
        assert saved_body == body.encode("utf-8")

    return naive_io, targeted_io, board_io


def report(version, results):
    lines = [f"""# Token benchmark

One task-management loop on 50, 200, and 1,000 synthetic tasks, measured with
`{version}`. Each pair of workspaces uses the same invented IDs, titles,
priorities, statuses, descriptions, acceptance criteria, and notes. The
fixture uses seed {SEED} and has one open `critical` task. Open means `todo` in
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
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"""]
    steps = []
    for size, naive, targeted, board in results:
        naive_bytes, targeted_bytes, board_bytes = (
            sum(read + write for read, write in workflow)
            for workflow in (naive, targeted, board)
        )
        lines.append(
            f"| {size:,} | {naive_bytes / targeted_bytes:,.2f}× | "
            f"{board_bytes / targeted_bytes:.2f}× | {naive_bytes:,} | {targeted_bytes:,} | "
            f"{board_bytes:,} | {naive_bytes / 4:,.2f} | {targeted_bytes / 4:,.2f} | "
            f"{board_bytes / 4:,.2f} |"
        )
        for step, *counts in zip(STEPS, naive, targeted, board):
            io = " | ".join(f"{read:,} / {write:,}" for read, write in counts)
            steps.append(f"| {size:,} | {step} | {io} |")
    lines.extend(["""
| Tasks | Step | Naive read / write (B) | Targeted read / write (B) | Tasklode read / write (B) |
| ---: | --- | ---: | ---: | ---: |""", *steps, """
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
"""])
    return "\n".join(lines)


def main():
    binary = next((path for profile in ("release", "debug")
                   for path in (ROOT / "target" / profile / "tasklode",
                                ROOT / "target" / profile / "tasklode.exe")
                   if path.is_file()), None)
    if binary is None:
        raise SystemExit("Build Tasklode with cargo build before running the benchmark.")
    version = run(binary, ROOT, "--version").decode("utf-8").strip()
    with TemporaryDirectory(prefix="tasklode-benchmark-") as temporary:
        results = [(size, *benchmark(binary, Path(temporary) / str(size), size)) for size in SIZES]
    output = report(version, results)
    (ROOT / "docs/benchmark.md").write_bytes(output.encode("utf-8"))
    print(output, end="")


if __name__ == "__main__":
    main()

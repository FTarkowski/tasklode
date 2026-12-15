"""Shared synthetic task data for the benchmark scripts."""

import json
from pathlib import Path
import random
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SEED = 42
DEBUG_BINARY = ROOT / "target/debug/tasklode"
TASK_COUNT = 200
VARIANTS = ("todo-md", "tasklode")


def card_path(board, number):
    return board / ".tasklode/boards/main" / f"TL-{number}-case-{number}.md"


def todo_entries(content):
    # shortcut: fixed fixture headings, use a Markdown parser for arbitrary documents.
    return re.finditer(rb"^### TL-(\d+) [^\n]*\n(?:(?!^#)[\s\S])*", content, re.M)


def run(binary, cwd, *args):
    return subprocess.run([binary, *args], cwd=cwd, check=True, stdout=subprocess.PIPE).stdout


def generate(binary, size, *, markdown=None, board=None, in_progress=()):
    if board is not None:
        run(binary, board, "init")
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
        if number in in_progress:
            status = "in-progress"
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
        # A nonzero final digit keeps moves from repairing the other cards’ ranks.
        rank = f"{number * 10 + 1:06d}"
        frontmatter = (
            f"---\ntype: task\nid: {task_id}\ntitle: {json.dumps(title)}\n"
            f"task_status: {status}\npriority: {priority}\nrank: '{rank}'\n"
            "created: 2026-01-01\n---\n\n"
        )
        if board is not None:
            card_path(board, number).write_bytes((frontmatter + body).encode("utf-8"))

    # Group by workstream so status changes replace one metadata line in place.
    backlog = "# Work backlog\n\n" + "\n".join(
        f"## {component.capitalize()}\n\n" + "\n".join(entries)
        for component, entries in sections.items()
    )
    if markdown is not None:
        (markdown / "TODO.md").write_bytes(backlog.encode("utf-8"))
    if board is not None:
        validation = run(binary, board, "validate")
        assert validation.strip() == f"ok: {size} tasks in 1 boards".encode(), validation

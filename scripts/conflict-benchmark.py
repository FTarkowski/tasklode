#!/usr/bin/env python3
"""Measure Git conflicts when independent snapshots edit or add synthetic tasks."""

import json
import os
from pathlib import Path
import random
import subprocess
from tempfile import TemporaryDirectory

from benchmark_fixture import (
    DEBUG_BINARY, SEED, TASK_COUNT, VARIANTS, card_path, generate, run, todo_entries,
)

COUNTS = (2, 4, 8)
NOTE = b"- Verified.\n"


def git(repo, *args, check=True):
    env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
    env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_MERGE_AUTOEDIT="no")
    return subprocess.run(
        ["git", "-c", "core.hooksPath=" + os.devnull, "-C", repo, *args],
        env=env, check=check, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
    )


def edit_task(repo, variant, number):
    if variant == "todo-md":
        path = repo / "TODO.md"
        before = path.read_bytes()
        (entry,) = (m for m in todo_entries(before) if int(m[1]) == number)
        old = entry[0]
        assert old.count(b"\nStatus: in-progress\n") == 1
        edited = old.replace(b"\nStatus: in-progress\n", b"\nStatus: done\n")
        end = len(edited.rstrip(b"\n")) + 1
        edited = edited[:end] + NOTE + edited[end:]
        path.write_bytes(before[:entry.start()] + edited + before[entry.end():])
        (saved,) = (m[0] for m in todo_entries(path.read_bytes()) if int(m[1]) == number)
        assert saved == edited and NOTE in saved
    else:
        path = card_path(repo, number)
        metadata, body = path.read_bytes().split(b"\n---\n\n", 1)
        assert b"task_status: in-progress" in metadata.splitlines()
        run(DEBUG_BINARY, repo, "move", f"TL-{number}", "--status", "done")
        run(DEBUG_BINARY, repo, "edit", f"TL-{number}", "--body", (b"\n" + body + NOTE).decode())
        updated, saved_body = path.read_bytes().split(b"\n---\n", 1)
        assert b"task_status: done" in updated.splitlines()
        assert saved_body == b"\n" + body + NOTE
    return path.relative_to(repo)


def add_task(repo, variant, worker):
    title = f"Follow-up case {worker:02}"
    allocated = TASK_COUNT + 1
    if variant == "todo-md":
        path = repo / "TODO.md"
        with path.open("ab") as todo:
            todo.write(f"\n### TL-{allocated} {title}\n\nStatus: todo\n".encode())
        return path.relative_to(repo)

    task = json.loads(run(DEBUG_BINARY, repo, "new", "--title", title, "--json"))
    assert task["id"] == f"TL-{allocated}", task
    return Path(task["path"])


def snapshot(repo):
    git(repo, "add", ".")
    return git(repo, "write-tree").stdout.decode().strip()


def measure(repo, variant, selected, adjacent, *, adding=False):
    git(repo, "init", "--template=")
    fixtures = {"markdown" if variant == "todo-md" else "board": repo}
    generate(DEBUG_BINARY, TASK_COUNT, in_progress=adjacent, **fixtures)
    base = snapshot(repo)

    # Each worker gets the same base. Tree objects model the branch tips
    # without creating refs or commits, even in the temporary repository.
    tips = []
    for number in selected:
        git(repo, "read-tree", "--reset", "-u", base)
        path = add_task(repo, variant, number) if adding else edit_task(repo, variant, number)
        tip = snapshot(repo)
        changed = git(repo, "diff-tree", "-r", "--name-only", "-z", base, tip).stdout.split(b"\0")
        assert changed == [path.as_posix().encode(), b""], changed
        tips.append(tip)

    current = base
    conflicts = 0
    for tip in tips:
        merge = git(repo, "merge-tree", "--write-tree", f"--merge-base={base}", current, tip, check=False)
        if merge.returncode == 1:
            conflicts += 1
        elif merge.returncode:
            raise RuntimeError(merge.stdout.decode(errors="replace"))
        else:
            current = merge.stdout.decode().strip()

    if adding:
        git(repo, "read-tree", "--reset", "-u", current)
        if variant == "todo-md":
            entries = todo_entries((repo / "TODO.md").read_bytes())
            assert sum(int(entry[1]) == TASK_COUNT + 1 for entry in entries) == len(tips) - conflicts
        else:
            assert conflicts == 0
            return conflicts, count_automatic_repairs(repo, len(tips))
    return conflicts, 0


def count_automatic_repairs(repo, count):
    board = card_path(repo, TASK_COUNT + 1).parent
    original = list(board.glob(f"TL-{TASK_COUNT + 1}-follow-up-case-*.md"))
    assert len(original) == count
    # A normal configuration write triggers repair without invoking renumber.
    run(DEBUG_BINARY, repo, "config", "id-prefix", "TL")
    expected = f"ok: {TASK_COUNT + count} tasks in 1 boards".encode()
    assert run(DEBUG_BINARY, repo, "validate").strip() == expected
    task_files = sorted(board.glob("TL-*-follow-up-case-*.md"))
    assert [int(path.name.split("-")[1]) for path in task_files] == list(
        range(TASK_COUNT + 1, TASK_COUNT + count + 1)
    )
    assert sum(b"updated_by: system" in path.read_bytes() for path in task_files) == count - 1
    assert sum(path.exists() for path in original) == 1
    return count - 1


def main():
    if not DEBUG_BINARY.is_file():
        raise SystemExit("Build target/debug/tasklode with cargo build first.")
    print(git(Path.cwd(), "--version").stdout.decode().strip())
    print(run(DEBUG_BINARY, Path.cwd(), "--version").decode().strip())
    with TemporaryDirectory(prefix="tasklode-conflicts-") as directory:
        root = Path(directory)
        generate(DEBUG_BINARY, TASK_COUNT, markdown=root)
        closest = [int(entry[1]) for entry in todo_entries((root / "TODO.md").read_bytes())][:8]
        generate(DEBUG_BINARY, TASK_COUNT, markdown=root, in_progress=closest)
        eligible = [
            int(entry[1]) for entry in todo_entries((root / "TODO.md").read_bytes())
            if b"\nStatus: in-progress\n" in entry[0]
        ]
        sampled = random.Random(SEED).sample(eligible, max(COUNTS))
        print("| Selection | K | TODO.md attempted / conflicts | Tasklode attempted / conflicts |")
        print("| --- | ---: | ---: | ---: |")
        for label, selection in (("Adjacent", closest), ("Seeded random", sampled)):
            for count in COUNTS:
                selected = selection[:count]
                results = []
                for variant in VARIANTS:
                    repo = root / f"{label}-{count}-{variant}"
                    repo.mkdir()
                    results.append(measure(repo, variant, selected, closest)[0])
                print(f"| {label} | {count} | {count} / {results[0]} | {count} / {results[1]} |")
        for label, selection in (("Adjacent", closest), ("Seeded random", sampled)):
            print(f"{label} merge order: " + ", ".join(f"TL-{n}" for n in selection))

        print("\n| Adding tasks | TODO.md attempted / conflicts | Tasklode attempted / conflicts | IDs repaired |")
        print("| ---: | ---: | ---: | ---: |")
        for count in COUNTS:
            results = []
            for variant in VARIANTS:
                repo = root / f"adding-{count}-{variant}"
                repo.mkdir()
                results.append(measure(repo, variant, range(1, count + 1), (), adding=True))
            print(f"| {count} | {count} / {results[0][0]} | {count} / {results[1][0]} | {results[1][1]} |")


if __name__ == "__main__":
    main()

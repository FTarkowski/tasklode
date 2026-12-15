#!/usr/bin/env python3
"""Measure Git conflicts when independent branches edit distinct synthetic tasks."""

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


def measure(repo, variant, selected, adjacent):
    git(repo, "init", "--initial-branch=main", "--template=")
    fixtures = {"markdown" if variant == "todo-md" else "board": repo}
    generate(DEBUG_BINARY, TASK_COUNT, in_progress=adjacent, **fixtures)
    git(repo, "config", "user.name", "Benchmark")
    git(repo, "config", "user.email", "benchmark@example.invalid")
    git(repo, "add", ".")
    git(repo, "commit", "-m", "Add synthetic tasks")
    base = git(repo, "rev-parse", "HEAD").stdout.decode().strip()

    for number in selected:
        git(repo, "switch", "-c", f"task-{number}", base)
        path = edit_task(repo, variant, number)
        changed = git(repo, "diff", "--name-only", "-z").stdout.split(b"\0")
        assert changed == [path.as_posix().encode(), b""], changed
        git(repo, "add", "--", str(path))
        git(repo, "commit", "-m", f"Finish TL-{number}")

    git(repo, "switch", "main")
    conflicts = 0
    for number in selected:
        merge = git(repo, "merge", f"task-{number}", check=False)
        if merge.returncode:
            if not git(repo, "ls-files", "--unmerged").stdout:
                raise RuntimeError(merge.stdout.decode(errors="replace"))
            conflicts += 1
            git(repo, "merge", "--abort")
    return conflicts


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
                    results.append(measure(repo, variant, selected, closest))
                print(f"| {label} | {count} | {count} / {results[0]} | {count} / {results[1]} |")
        for label, selection in (("Adjacent", closest), ("Seeded random", sampled)):
            print(f"{label} merge order: " + ", ".join(f"TL-{n}" for n in selection))


if __name__ == "__main__":
    main()

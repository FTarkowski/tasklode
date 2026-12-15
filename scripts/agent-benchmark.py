#!/usr/bin/env python3
"""Measure reported session usage and verify the resulting task status."""

import argparse
import json
import os
from pathlib import Path
import shlex
import statistics
import subprocess
from tempfile import TemporaryDirectory

from benchmark_fixture import DEBUG_BINARY, TASK_COUNT, VARIANTS, card_path, generate, todo_entries

TASK_PROMPT = (
    "Take the highest-priority open task, read it, mark it in progress, "
    "then mark it done with a one-line note saying it was verified. "
)
PROMPTS = {
    "baseline": "Reply with the word ok.",
    "todo-md": TASK_PROMPT + "Tasks live in TODO.md.",
    "tasklode": TASK_PROMPT + "Tasks are managed with the tasklode CLI (on PATH); "
    "run tasklode --help if needed.",
}
METRICS = ("input_tokens", "cached_input_tokens", "output_tokens", "reasoning_output_tokens")


def parse_usage(output):
    for line in reversed(output.splitlines()):
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(event, dict) and event.get("type") == "turn.completed":
            usage = event.get("usage")
            if isinstance(usage, dict):
                return {metric: usage.get(metric) for metric in METRICS}
            break
    return dict.fromkeys(METRICS)


def task_status(repo, variant, status):
    if variant == "todo-md":
        path = repo / "TODO.md"
        if not path.is_file():
            return False
        entries = [entry[0] for entry in todo_entries(path.read_bytes())
                   if int(entry[1]) == TASK_COUNT]
        return len(entries) == 1 and f"Status: {status}".encode() in entries[0].splitlines()
    path = card_path(repo, TASK_COUNT)
    if not path.is_file():
        return False
    metadata = path.read_bytes().split(b"\n---\n", 1)
    return len(metadata) == 2 and f"task_status: {status}".encode() in metadata[0].splitlines()


def run_case(repo, variant, dry_run):
    command = [
        "codex", "exec", "--json", "--ephemeral", "--skip-git-repo-check",
        "-s", "workspace-write", "-c", "model_reasoning_effort=low", "-C", str(repo),
        PROMPTS[variant],
    ]
    path_prefix = str(DEBUG_BINARY.parent)
    if dry_run:
        print(f"PATH={shlex.quote(path_prefix)}:\"$PATH\" {shlex.join(command)}")
        return None

    subprocess.run(
        ["git", "init", "--quiet", "--template=", repo], check=True,
    )
    if variant != "baseline":
        fixtures = {"markdown" if variant == "todo-md" else "board": repo}
        generate(DEBUG_BINARY, TASK_COUNT, **fixtures)
        assert task_status(repo, variant, "todo")

    env = dict(os.environ, PATH=path_prefix + os.pathsep + os.environ.get("PATH", os.defpath))
    result = subprocess.run(command, cwd=repo, env=env, stdout=subprocess.PIPE,
                            text=True, encoding="utf-8", errors="replace")
    return {
        "returncode": result.returncode,
        "success": task_status(repo, variant, "done") if variant != "baseline" else None,
        "usage": parse_usage(result.stdout),
    }


def above_baseline(usage, baseline):
    return {
        metric: usage[metric] - baseline[metric]
        if usage[metric] is not None and baseline[metric] is not None else None
        for metric in METRICS
    }


def markdown(results):
    header = "| Variant | Final status done | " + " | ".join(
        f"{metric} (raw / above baseline)" for metric in METRICS
    ) + " |"
    lines = [header, "| --- | ---: | ---: | ---: | ---: | ---: |"]
    for variant in ("baseline", *VARIANTS):
        cases = [run[variant] for run in results]
        cells = []
        for metric in METRICS:
            medians = []
            for key in ("usage", "above_baseline"):
                values = [case[key][metric] for case in cases if case[key][metric] is not None]
                medians.append(f"{statistics.median(values):g}" if values else "—")
            cells.append(" / ".join(medians))
        successes = "—" if variant == "baseline" else f"{sum(case['success'] for case in cases)}/{len(cases)}"
        lines.append(f"| {variant} | {successes} | " + " | ".join(cells) + " |")
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--dry-run", action="store_true", help="print commands without running sessions")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be at least 1")
    if not args.dry_run and not DEBUG_BINARY.is_file():
        parser.exit(1, "Build target/debug/tasklode with cargo build first.\n")

    results = []
    with TemporaryDirectory(prefix="tasklode-sessions-") as directory:
        for index in range(1, args.runs + 1):
            cases = {}
            for variant in ("baseline", *VARIANTS):
                repo = Path(directory) / f"{index}-{variant}"
                repo.mkdir()
                cases[variant] = run_case(repo, variant, args.dry_run)
            if not args.dry_run:
                for case in cases.values():
                    case["above_baseline"] = above_baseline(case["usage"], cases["baseline"]["usage"])
                results.append({"run": index, **cases})

    if not args.dry_run:
        Path("agent-benchmark.json").write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
        table = markdown(results)
        Path("agent-benchmark.md").write_text(table, encoding="utf-8")
        print(table, end="")


if __name__ == "__main__":
    main()

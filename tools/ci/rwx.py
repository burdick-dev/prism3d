"""Emit the required RWX checks for the same tested merge as Repository."""

import json
import os
import sys
from collections.abc import Mapping, Sequence
from pathlib import Path

from tools.ci.changes import Selection, write_selection
from tools.ci.rwx_browser import browser_tasks
from tools.ci.rwx_checks import check_tasks
from tools.ci.rwx_evidence import bind_inputs
from tools.ci.rwx_owners import Task, coverage_gate, coverage_task, rust_tasks, web_tasks
from tools.process import ToolError, exit_status


def tasks_for(plan: Selection) -> list[Task]:
    tasks = [*check_tasks(plan), *rust_tasks(plan), *web_tasks(plan), *browser_tasks(plan)]
    # Match git/clone's metadata-only cache policy without changing the public tested-merge checkout.
    for task in tasks:
        uses = task["use"]
        if isinstance(uses, list) and "captain" in uses:
            env = task.setdefault("env", {})
            assert isinstance(env, dict)
            env.update(
                {
                    "REPORT_SHA": {"value": "${{ init.head-sha }}", "cache-key": "excluded"},
                    "REPORT_BRANCH": {"value": "${{ init.head-branch }}", "cache-key": "excluded"},
                    "REPORT_SUBJECT": {"value": "${{ tasks.selection.values.head-subject }}", "cache-key": "excluded"},
                }
            )
    if plan.coverage:
        tasks.extend([coverage_task(plan), coverage_gate(plan)])
    return tasks


def setup(tasks: Sequence[Task]) -> dict[str, bool]:
    """Skip installers as well as tests on an empty plan."""
    dependencies: set[str] = set()
    for task in tasks:
        uses = task["use"]
        if isinstance(uses, str):
            dependencies.add(uses)
        elif isinstance(uses, list):
            dependencies.update(uses)
        else:
            raise ToolError(f"Invalid RWX dependencies for {task['key']}")
    return {
        "captain": "captain" in dependencies,
        "bun": bool(dependencies & {"bun", "web-dependencies"}),
        "web": "web-dependencies" in dependencies,
        "rust": bool(dependencies & {"rust", "rust-tools"}),
        "instrument": "rust-tools" in dependencies,
    }


def generate(env: Mapping[str, str]) -> None:
    tasks = tasks_for(write_selection(env))
    bind_inputs(tasks)
    for name, required in setup(tasks).items():
        (Path(env["RWX_VALUES"]) / name).write_text("yes" if required else "no")
    if tasks:
        # JSON is YAML; never interpolate changed paths or PR metadata into commands.
        (Path(env["RWX_DYNAMIC_TASKS"]) / "checks.yml").write_text(json.dumps(tasks, indent=2))


def main(argv: Sequence[str]) -> int:
    del argv
    return exit_status(lambda: generate(os.environ))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

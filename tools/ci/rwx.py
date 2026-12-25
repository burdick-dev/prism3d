"""Emit the required RWX checks for the tested PR merge or Main push."""

import json
import os
import sys
from collections.abc import Mapping, Sequence
from dataclasses import replace
from pathlib import Path

from tools.ci.changes import FULL, Selection, write_selection
from tools.ci.coverage.owners import owners_at
from tools.ci.pr_merge import tested_merge
from tools.ci.rwx_browser import browser_tasks
from tools.ci.rwx_checks import check_tasks
from tools.ci.rwx_evidence import bind_inputs
from tools.ci.rwx_owners import Task, coverage_gate, coverage_task, rust_tasks, web_dependencies, web_tasks
from tools.process import ToolError, exit_status, output


def tasks_for(plan: Selection, base: str = "origin/main") -> list[Task]:
    tasks = [*check_tasks(plan), *rust_tasks(plan), *web_tasks(plan), *browser_tasks(plan, base)]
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


def main_tasks(sha: str) -> list[Task]:
    """Warm the same content-keyed graph on push that PRs use for the exact first parent."""
    web = frozenset(flag.removesuffix("-web") for flag in owners_at(sha) if flag.endswith("-web"))
    plan = replace(FULL, web=web)
    source: Task = {
        "key": "main-source",
        "use": "selection",
        "cache": False,
        "env": {"MAIN_SHA": sha},
        "run": 'git checkout --detach "$MAIN_SHA"\ntest "$(git rev-parse HEAD)" = "$MAIN_SHA"',
    }
    return [
        source,
        web_dependencies(main=True),
        *rust_tasks(plan, main=True),
        *web_tasks(plan, main=True),
        coverage_task(plan, main=True),
    ]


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


def pr_tasks(env: Mapping[str, str]) -> list[Task]:
    plan = write_selection(env)
    base = tested_merge(env).base_sha if plan.coverage else ""
    tasks = tasks_for(plan, base)
    # Bind only tested-merge producers, before adding installers and first-parent tasks.
    bind_inputs(tasks)
    if setup(tasks)["web"]:
        tasks.append(web_dependencies(main=False))
    if base:
        tasks.extend(main_tasks(base))
    return tasks


def generate(env: Mapping[str, str]) -> None:
    if env.get("PR_NUMBER") == "main":
        sha = output(["git", "rev-parse", "HEAD"]).strip()
        if sha != env["HEAD_SHA"]:
            raise ToolError(f"Main checkout {sha} does not match the push")
        tasks = main_tasks(sha)
    else:
        tasks = pr_tasks(env)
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

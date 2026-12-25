"""Decide whether the Repository check passes from the results of every other job."""

import json
import os
import sys
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from tools.ci.changes import APPS, INTEGRATIONS, SERVICES, TOOL_JOBS, WEB, Selection
from tools.ci.check_inputs import CHECKS
from tools.ci.rust_owners import LINT_PACKAGES, RUST_LANES
from tools.e2e.hosted import COMPOSED_BACKENDS, STANDALONE
from tools.e2e.images import groups

JOBS = frozenset(
    {
        "changes",
        "scripts",
        "lint",
        "package",
        "rust-lint",
        "service",
        "rust-report",
        "web-build",
        "web-release",
        "app-browser",
        "images",
        "e2e",
        "coverage",
    }
)


class InvalidChangesError(Exception):
    """The change filter returned missing or invalid suite selection."""


@dataclass(frozen=True)
class Unexpected:
    """A job that did not end the way the change filter requires."""

    job: str
    result: str
    expected: str


def intended_skips(plan: Selection) -> frozenset[str]:
    """Name the jobs that should be skipped for this selection. Every other job must succeed."""
    return frozenset(
        job
        for job, selected in {
            **{job: job in plan.tool_jobs for job in TOOL_JOBS},
            "rust-lint": plan.rust_lint,
            "service": plan.rust_lanes,
            "rust-report": plan.rust_lanes,
            "web-build": plan.web,
            "web-release": plan.web,
            "app-browser": plan.browser,
            "images": plan.sandboxes,
            "e2e": plan.sandboxes,
            "coverage": plan.coverage,
        }.items()
        if not selected
    )


def owners(flags: Mapping[str, str], key: str, known: frozenset[str]) -> frozenset[str]:
    """Parse an exact set of known cells; an absent list is not an empty list."""
    try:
        values = json.loads(flags[key])
    except (KeyError, TypeError, json.JSONDecodeError) as error:
        raise InvalidChangesError from error
    if not isinstance(values, list) or any(not isinstance(value, str) or value not in known for value in values):
        raise InvalidChangesError
    if len(set(values)) != len(values):
        raise InvalidChangesError
    return frozenset(values)


def selection(jobs: Mapping[str, Any]) -> Selection:
    """A missing or malformed selection is not an intentional skip."""
    flags = jobs.get("changes", {}).get("outputs") or {}
    backends = owners(flags, "composed-backends", frozenset(COMPOSED_BACKENDS))
    if backends not in (frozenset(), frozenset(COMPOSED_BACKENDS)):
        raise InvalidChangesError
    plan = Selection(
        owners(flags, "service-owners", SERVICES),
        owners(flags, "web-owners", WEB),
        owners(flags, "browser-apps", APPS),
        COMPOSED_BACKENDS if backends else (),
        owners(flags, "rust-integration", INTEGRATIONS),
        owners(flags, "checks", CHECKS),
        owners(flags, "standalone-owners", STANDALONE),
    )
    images = frozenset(groups(plan.sandboxes))
    expected = {
        "image-groups": (images, images),
        "e2e-suites": (frozenset(plan.sandboxes), frozenset(plan.sandboxes)),
        "coverage-owners": (frozenset(plan.coverage), frozenset(plan.coverage)),
        "rust-lanes": (RUST_LANES, plan.rust_lanes),
        "rust-lint": (frozenset(LINT_PACKAGES), plan.rust_lint),
        "tool-jobs": (TOOL_JOBS, plan.tool_jobs),
    }
    for name, (known, selected) in expected.items():
        if owners(flags, name, known) != selected:
            raise InvalidChangesError
    if plan.rust_lanes and not plan.service:
        # No Rust report should be silently discarded without source-owner coverage.
        raise InvalidChangesError
    return plan


def unexpected(jobs: Mapping[str, Any], plan: Selection) -> list[Unexpected]:
    """List every job whose result is not the one required. An empty list passes the gate."""
    skipped = intended_skips(plan)
    found = []
    for name in sorted(JOBS | jobs.keys()):
        expected = "skipped" if name in skipped else "success"
        result = jobs.get(name, {}).get("result", "missing")
        if result != expected:
            found.append(Unexpected(name, result, expected))
    return found


def receipts(plan: Selection, directory: Path, sha: str) -> list[Unexpected]:
    """Verify each selected browser/backend cell finished on the tested SHA."""
    expected = {*(f"browser-{app}" for app in plan.browser), *plan.sandboxes}
    actual = {path.name: path for path in directory.iterdir()} if directory.is_dir() else {}
    problems = [Unexpected(name, "missing", "receipt") for name in sorted(expected - actual.keys())]
    problems.extend(Unexpected(name, "unexpected", "no receipt") for name in sorted(actual.keys() - expected))
    for name in sorted(expected & actual.keys()):
        path = actual[name]
        if not path.is_file() or path.read_text().strip() != sha:
            problems.append(Unexpected(name, "invalid", "receipt for tested merge"))
    return problems


def main(argv: Sequence[str]) -> int:
    """Read the `needs` context as JSON from the JOBS environment variable."""
    del argv
    try:
        jobs = json.loads(os.environ["JOBS"])
        plan = selection(jobs)
        problems = unexpected(jobs, plan)
    except InvalidChangesError:
        print("Missing or invalid changes result", file=sys.stderr)
        return 1
    if not problems:
        problems = receipts(plan, Path(os.environ["RECEIPTS"]), os.environ["GITHUB_SHA"])
    for problem in problems:
        print(f"{problem.job}: {problem.result} (expected {problem.expected})", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

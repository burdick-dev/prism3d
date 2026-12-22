"""Decide whether the Repository check passes from the results of every other job."""

import json
import os
import sys
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from typing import Any

RUST_ONLY = frozenset({"rust-lint", "rust-shard", "rust-build"})
WEB_ONLY = frozenset({"web-build"})


class InvalidChangesError(Exception):
    """The change filter did not say whether Rust and web were selected."""


@dataclass(frozen=True)
class Unexpected:
    """A job that did not end the way the change filter requires."""

    job: str
    result: str
    expected: str


def intended_skips(rust: bool, web: bool) -> frozenset[str]:
    """Name the jobs that should be skipped for this selection. Every other job must succeed."""
    # #573: Hosted E2E is temporarily local-only, even when Rust or web checks are selected.
    skipped = {"e2e"}
    if not rust:
        skipped |= RUST_ONLY
    if not web:
        skipped |= WEB_ONLY
    if not rust and not web:
        skipped.add("coverage")
    return frozenset(skipped)


def selection(jobs: Mapping[str, Any]) -> tuple[bool, bool]:
    """Read the change filter's outputs. A missing or malformed flag is not a documentation-only change."""
    flags = jobs.get("changes", {}).get("outputs") or {}
    values = [flags.get(key) for key in ("rust", "web")]
    if any(value not in ("true", "false") for value in values):
        raise InvalidChangesError
    return values[0] == "true", values[1] == "true"


def unexpected(jobs: Mapping[str, Any]) -> list[Unexpected]:
    """List every job whose result is not the one required. An empty list passes the gate."""
    skipped = intended_skips(*selection(jobs))
    found = []
    for name, job in jobs.items():
        expected = "skipped" if name in skipped else "success"
        if job["result"] != expected:
            found.append(Unexpected(name, job["result"], expected))
    return found


def main(argv: Sequence[str]) -> int:
    """Read the `needs` context as JSON from the JOBS environment variable."""
    del argv
    try:
        problems = unexpected(json.loads(os.environ["JOBS"]))
    except InvalidChangesError:
        print("Missing or invalid changes result", file=sys.stderr)
        return 1
    for problem in problems:
        print(f"{problem.job}: {problem.result} (expected {problem.expected})", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

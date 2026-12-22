"""Decide which suites a pull request needs from the files it changed."""

import fnmatch
import os
import subprocess
import sys
from collections.abc import Iterable, Sequence
from dataclasses import dataclass
from pathlib import Path

# Shell `case` patterns, where `*` also matches `/`.
DOCUMENTATION = (
    "README.md",
    "LICENSE",
    "AGENTS.md",
    "CONTRIBUTING.md",
    "SECURITY.md",
    "docs/*",
    ".github/ISSUE_TEMPLATE/*",
    ".github/PULL_REQUEST_TEMPLATE.md",
    ".github/CODEOWNERS",
    "*.md",
)
WEB = (
    "web/*",
    "apps/*/web/*",
    "host/web/*",
    "shared/web/*",
    "package.json",
    "bun.lock",
    "biome.json",
    "e2e/bare-host.*.ts",
    "tools/ci/coverage/web_lcov.py",
    "tools/ci/lit_build.py",
    "tools/ci/lit_publications.py",
)
BOTH = (".github/workflows/*", ".github/actions/publish-coverage/*", "codecov.yml")
EVERYTHING = None


@dataclass(frozen=True)
class Selection:
    """Whether the Rust suite and the web suite must run."""

    rust: bool
    web: bool


def matches(path: str, patterns: Iterable[str]) -> bool:
    """Say whether a path matches any pattern."""
    return any(fnmatch.fnmatchcase(path, pattern) for pattern in patterns)


def suites(path: str) -> Selection:
    """The suites one changed path selects."""
    if matches(path, DOCUMENTATION):
        return Selection(rust=False, web=False)
    if matches(path, WEB):
        return Selection(rust=False, web=True)
    return Selection(rust=True, web=matches(path, BOTH))


def select(changed: Sequence[str] | None) -> Selection:
    """Select suites for the changed paths. No base, or an empty diff, selects both.

    Documentation selects nothing. The web sources, their build settings and their tooling select
    web. Workflows, the coverage action and codecov.yml select both. Any other file selects Rust.
    """
    paths = [path for path in changed or () if path]
    if changed is EVERYTHING or not paths:
        return Selection(rust=True, web=True)
    selected = [suites(path) for path in paths]
    return Selection(rust=any(s.rust for s in selected), web=any(s.web for s in selected))


def main(argv: Sequence[str]) -> int:
    """Compare HEAD with the base commit in BASE and write `rust` and `web` to GITHUB_OUTPUT."""
    del argv
    base = os.environ.get("BASE", "")
    changed = None
    if base:
        command = ["git", "diff", "--no-renames", "--name-only", "-z", base, "HEAD"]
        diff = subprocess.run(command, capture_output=True, text=True, check=True)
        changed = diff.stdout.split("\0")
    selection = select(changed)
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as output:
        output.write(f"rust={str(selection.rust).lower()}\nweb={str(selection.web).lower()}\n")
    print(f"Rust build required: {selection.rust}\nWeb tests required: {selection.web}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

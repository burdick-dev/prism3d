"""Decide which suites a pull request needs from the files it changed."""

import fnmatch
import json
import os
import sys
from collections.abc import Iterable, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path

from tools.ci.browser_apps import browser_apps, published_uses
from tools.ci.pr_merge import tested_merge
from tools.process import exit_status, output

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


def select(changed: Sequence[str]) -> Selection:
    """Select suites for the changed paths. An empty diff selects both.

    Documentation selects nothing. The web sources, their build settings and their tooling select
    web. Workflows, the coverage action and codecov.yml select both. Any other file selects Rust.
    """
    paths = [path for path in changed if path]
    if not paths:
        return Selection(rust=True, web=True)
    selected = [suites(path) for path in paths]
    return Selection(rust=any(s.rust for s in selected), web=any(s.web for s in selected))


def write_selection(env: Mapping[str, str]) -> None:
    """Compare the tested merge with its base parent and write the selected suites."""
    merge = tested_merge(env)
    command = ["git", "diff", "--no-renames", "--name-only", "-z", merge.base_sha, merge.merge_sha, "--"]
    changed = list(filter(None, output(command).split("\0")))
    selection = select(changed)
    browser_paths = [path for path in changed if not matches(path, DOCUMENTATION)]
    apps = browser_apps(browser_paths, published_uses(Path.cwd())) if browser_paths or not changed else []
    with Path(env["GITHUB_OUTPUT"]).open("a") as outputs:
        outputs.write(f"rust={str(selection.rust).lower()}\nweb={str(selection.web).lower()}\n")
        outputs.write(f"browser-apps={json.dumps(apps, separators=(',', ':'))}\n")
    print(f"Rust build required: {selection.rust}\nWeb tests required: {selection.web}")
    print(f"Isolated browser suites: {apps}")


def main(argv: Sequence[str]) -> int:
    """Return the exit status for the change filter."""
    del argv
    return exit_status(lambda: write_selection(os.environ))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

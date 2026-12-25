"""Lint the selected paths with the repository's one Biome configuration."""

import json
import os
import sys
from collections.abc import Sequence

from tools.ci.browser_apps import APP_PATHS
from tools.process import ToolError, exit_status, run

PATHS = {**{app: f"apps/{app}/web" for app in APP_PATHS}, "host": "host/web", "shared": "shared/web"}


def lint_paths(owners: Sequence[str], checks: Sequence[str]) -> tuple[str, ...]:
    """Keep owner inputs separate from global config and browser tooling."""
    if unknown := sorted(set(owners) - PATHS.keys()):
        raise ToolError(f"Unknown Biome owners: {', '.join(unknown)}. Choose from {', '.join(sorted(PATHS))}")
    if "biome-config" in checks:
        return (".",)
    paths = {PATHS[owner] for owner in owners}
    if "site" in checks:
        paths.add("site")
    if "browser-tooling" in checks:
        paths.add("e2e")
    if "catalog-script" in checks:
        paths.add("scripts")
    if not paths:
        raise ToolError("No paths selected for Biome")
    return tuple(sorted(paths))


def main(argv: Sequence[str]) -> int:
    """Lint explicit local owners or read the selection from the workflow."""

    def lint() -> None:
        paths = (
            lint_paths(argv, [])
            if argv
            else lint_paths(json.loads(os.environ["WEB_OWNERS"]), json.loads(os.environ["CHECKS"]))
        )
        run(["bunx", "--no-install", "biome", "ci", "--error-on-warnings", *paths])

    return exit_status(lint)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

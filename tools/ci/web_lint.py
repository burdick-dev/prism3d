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
    if not PATHS.keys() >= set(owners):
        raise ToolError("Unknown Biome owners")
    if "biome-config" in checks:
        return (".",)
    paths = {PATHS[owner] for owner in owners}
    if "browser-tooling" in checks:
        paths.add("e2e")
    if "catalog-script" in checks:
        paths.add("scripts")
    if not paths:
        raise ToolError("No paths selected for Biome")
    return tuple(sorted(paths))


def main(argv: Sequence[str]) -> int:
    """Read the selected owners and extra checks from the workflow."""
    del argv

    def lint() -> None:
        run(
            [
                "bunx",
                "--no-install",
                "biome",
                "ci",
                "--error-on-warnings",
                *lint_paths(json.loads(os.environ["WEB_OWNERS"]), json.loads(os.environ["CHECKS"])),
            ]
        )

    return exit_status(lint)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

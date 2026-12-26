"""Run only the Figma scenarios in the existing isolated app suites, sharing the sandbox turn."""

import os
import socket
import sys
from collections.abc import Sequence
from contextlib import chdir

from tools.e2e.sandbox import E2E, take_turn
from tools.packaging.checks import exit_on_signals
from tools.process import ROOT, ToolError, exit_status, run, run_test


def scenarios(app: str) -> int:
    run(["bun", "run", "--cwd", f"apps/{app}/web", "build", "--logLevel", "warn"], cwd=ROOT)
    with chdir(E2E):
        command = ["node_modules/.bin/playwright", "test", "-c", "apps.config.ts", "figma.browser.ts"]
        return run_test(command, {**os.environ, "PRISM3D_BROWSER_APP": app})


def check(args: Sequence[str]) -> None:
    available = sorted(path.parent.name for path in E2E.glob("apps/*/figma.browser.ts"))
    apps = args or available
    if not apps or not set(apps) <= set(available):
        raise ToolError(f"Expected owners from {available}")
    exit_on_signals()
    for directory in (ROOT, E2E):
        run(["bun", "install", "--frozen-lockfile"], cwd=directory)
    run(["bunx", "playwright", "install", "chromium"], cwd=E2E)
    with socket.socket() as place:
        take_turn(place)
        failed = [app for app in apps if scenarios(app)]
    if failed:
        raise ToolError(f"Component checks failed: {failed}")


def main(argv: Sequence[str]) -> int:
    return exit_status(lambda: check(argv))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

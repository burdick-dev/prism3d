"""Build two web trees and run the same isolated Playwright scenarios against each."""

import os
import socket
import sys
from collections.abc import Sequence
from contextlib import chdir
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from tools.e2e.sandbox import E2E, take_turn
from tools.e2e.visual_report import write_report
from tools.packaging.checks import exit_on_signals
from tools.process import ROOT, ToolError, exit_status, output, run, run_test

SCREENS = {"printers": "fleet", "filament": "my-spools"}
INSTALL = ["bun", "install", "--frozen-lockfile"]


def export_main(sha: str, directory: Path) -> Path:
    """Keep main's workspace, lockfile and generated assets away from the candidate's."""
    source = directory / "main"
    archive = directory / "main.zip"
    paths = [
        "apps/*/web/*",
        "apps/*/help/*",
        "host/web",
        "shared/web",
        "e2e",
        "site/package.json",
        "package.json",
        "bun.lock",
    ]
    run(["git", "archive", "--format=zip", "--output", archive, sha, "--", *paths], cwd=ROOT)
    with ZipFile(archive) as workspace:
        workspace.extractall(source)
    return source


def render(source: Path, captures: Path) -> None:
    for app, screen in SCREENS.items():
        run(["bun", "run", "--cwd", f"apps/{app}/web", "build", "--logLevel", "warn"], cwd=source)
        env = {
            **os.environ,
            "PRISM3D_BROWSER_APP": app,
            "PRISM3D_VISUAL_HOST": str(source / "e2e"),
            "TMPDIR": str(captures.parent),
        }
        # Wait on Playwright itself, not a bunx launcher that can exit before its children.
        command = ["node_modules/.bin/playwright", "test", "-c", "visual.config.ts", "--output", str(captures / screen)]
        with chdir(E2E):
            if status := run_test(command, env):
                raise ToolError(f"Visual capture of {screen} from {source} exited {status}")


def compare() -> None:
    exit_on_signals()
    sha = output(["git", "rev-parse", "--verify", "origin/main^{commit}"], cwd=ROOT).strip()
    with TemporaryDirectory(prefix="prism3d-visual-") as scratch, socket.socket() as place:
        work = Path(scratch)
        main = export_main(sha, work)
        # The candidate scenarios also import web fixtures when driving main.
        run(INSTALL, cwd=ROOT)
        run(INSTALL, cwd=main)
        run(INSTALL, cwd=E2E)
        run(["bunx", "playwright", "install", "chromium"], cwd=E2E)
        take_turn(place)
        render(main, work / "before")
        render(ROOT, work / "after")
        (ROOT / "target").mkdir(exist_ok=True)
        with TemporaryDirectory(prefix="visual-", dir=ROOT / "target") as staging:
            report = Path(staging).with_name(f"{Path(staging).name}-report")
            write_report(work, Path(staging), sha, SCREENS.values())
            Path(staging).rename(report)
        print(report / "report.json")


def main(argv: Sequence[str]) -> int:
    if argv:
        print("Usage: python3 -m tools.e2e.visual", file=sys.stderr)
        return 2
    try:
        return exit_status(compare)
    except OSError as error:
        print(f"Cannot render visual report: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

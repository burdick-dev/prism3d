"""Build two web trees and run the same isolated Playwright scenarios against each."""

import os
import socket
import sys
from collections.abc import Sequence
from contextlib import chdir
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import BadZipFile, ZipFile

from tools.e2e.sandbox import E2E, take_turn
from tools.e2e.visual_report import write_report
from tools.packaging.checks import exit_on_signals
from tools.process import ROOT, ToolError, exit_status, output, run, run_test

# The screens each app's visual.capture.ts writes.
APP_SCREENS = {
    "printers": ("fleet",),
    "filament": ("my-spools",),
    "projects": ("library", "project", "add-to-library", "my-designs"),
    "settings": ("settings",),
    "help": ("help", "help-article"),
}
SCREENS = tuple(screen for screens in APP_SCREENS.values() for screen in screens)
INSTALL = ["bun", "install", "--frozen-lockfile"]


def archive_main(sha: str, archive: Path) -> None:
    """Keep main's workspace, lockfile and generated assets away from the candidate's."""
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


def unpack_main(sha: str, archive: Path, source: Path) -> None:
    with ZipFile(archive) as workspace:
        # git archive records the commit ID in the ZIP comment.
        if workspace.comment != sha.encode():
            raise ToolError(f"{archive} does not contain main at {sha}")
        workspace.extractall(source)
    run(INSTALL, cwd=source)


def render(source: Path, captures: Path) -> None:
    for app in APP_SCREENS:
        run(["bun", "run", "--cwd", f"apps/{app}/web", "build", "--logLevel", "warn"], cwd=source)
        env = {
            **os.environ,
            "PRISM3D_BROWSER_APP": app,
            "PRISM3D_VISUAL_HOST": str(source / "e2e"),
            "PRISM3D_VISUAL_CAPTURES": str(captures),
            "TMPDIR": str(captures.parent),
        }
        # Wait on Playwright itself, not a bunx launcher that can exit before its children.
        with TemporaryDirectory(dir=captures.parent) as results, chdir(E2E):
            command = ["node_modules/.bin/playwright", "test", "-c", "visual.config.ts", "--output", results]
            if status := run_test(command, env):
                raise ToolError(f"Visual capture of {app} from {source} exited {status}")


def compare() -> None:
    exit_on_signals()
    sha = output(["git", "rev-parse", "--verify", "origin/main^{commit}"], cwd=ROOT).strip()
    with TemporaryDirectory(prefix="prism3d-visual-") as scratch, socket.socket() as place:
        work = Path(scratch)
        main = work / "main"
        archive_main(sha, work / "main.zip")
        unpack_main(sha, work / "main.zip", main)
        # The candidate scenarios also import web fixtures when driving main.
        run(INSTALL, cwd=ROOT)
        run(INSTALL, cwd=E2E)
        run(["bunx", "playwright", "install", "chromium"], cwd=E2E)
        take_turn(place)
        render(main, work / "before")
        render(ROOT, work / "after")
        (ROOT / "target").mkdir(exist_ok=True)
        with TemporaryDirectory(prefix="visual-", dir=ROOT / "target") as staging:
            report = Path(staging).with_name(f"{Path(staging).name}-report")
            write_report(work, Path(staging), sha, SCREENS)
            Path(staging).rename(report)
        print(report / "report.json")


def hosted(stage: str) -> None:
    """Only the base task can be restored. Check its identity before comparing a fresh merge."""
    exit_on_signals()
    sha = os.environ.get("MAIN_SHA")
    if not sha:
        raise ToolError("Missing tested merge's first parent (MAIN_SHA)")
    work = ROOT / "target/visual"
    archive = work / "main.zip"
    before = work / "before"
    if stage == "export":
        work.mkdir(parents=True)
        archive_main(sha, archive)
        return
    with socket.socket() as place, TemporaryDirectory() as directory:
        take_turn(place)
        if stage == "base":
            source = Path(directory) / "main"
            unpack_main(sha, archive, source)
            render(source, before)
            (before / "commit").write_text(sha)
            return
        if (before / "commit").read_text() != sha:
            raise ToolError(f"Expected visual captures from main at {sha}")
        render(ROOT, work / "after")
        write_report(work, work / "report", sha, SCREENS)


def main(argv: Sequence[str]) -> int:
    if argv and (len(argv) != 1 or argv[0] not in ("export", "base", "report")):
        print("Usage: python3 -m tools.e2e.visual [export|base|report]", file=sys.stderr)
        return 2
    try:
        return exit_status(lambda: hosted(argv[0]) if argv else compare())
    except (OSError, BadZipFile) as error:
        print(f"Cannot render visual report: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

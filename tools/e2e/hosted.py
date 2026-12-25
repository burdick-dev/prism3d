"""Prepare Compose builds and run the selected disposable browser sandbox on Actions or RWX."""

import os
import sys
from collections.abc import Sequence

from tools.e2e import sandbox
from tools.process import ROOT, ToolError, exit_status, run

COMPOSED_BACKENDS = ("postgres",)
OWNER_SANDBOXES = {"printers": "printers", "filament": "standalone", "projects": "projects"}
STANDALONE = frozenset(OWNER_SANDBOXES)
OWNER_ENGINES = ("sqlite", "postgres")
PRINTERS_DIST = ROOT / "host/web/dist-release/printers-only"


def sandbox_args(cell: str) -> list[str]:
    """The build is engine-independent for an owner; the runtime overlay is not."""
    name, _, engine = cell.rpartition("-")
    if name == "composed" and engine in COMPOSED_BACKENDS:
        return [cell]
    if name in OWNER_SANDBOXES and engine in OWNER_ENGINES:
        suite = OWNER_SANDBOXES[name]
        args = [suite, "--engine", engine]
        if sandbox.SUITES[suite].config != "owner.config.ts":
            args.extend(["--config", "owner.config.ts"])
        return args
    raise ToolError(f"Unknown hosted sandbox: {cell}")


def printers_web() -> None:
    """Build only the publications used by the Printers-only release."""
    for app in ("printers", "settings"):
        run(["bun", "run", "--cwd", f"apps/{app}/web", "build"], cwd=ROOT)
    run(["bun", "run", "--filter", "@prism3d/host", "build:printers-only"], cwd=ROOT)


def bake(name: str) -> None:
    """Write the selected sandbox's Compose targets to stdout, never start its services."""
    suite = sandbox.SUITES[name]
    files = [arg for path in suite.files for arg in ("-f", path)]
    # Compose interpolates even runtime-only bindings during build --print.
    env = dict(os.environ) | sandbox.published(suite, range(1, len(suite.ports) + 1))
    # Never read a real session key into the build plan. Sandbox generates fresh keys at runtime.
    env.update(dict.fromkeys(suite.secrets, "build-only"))
    compose = ["docker", "compose", "--env-file", "/dev/null", "-p", env[sandbox.COMPOSED_IMAGE_PROJECT]]
    run([*compose, *files, "build", "--print"], cwd=ROOT, env=env)


def main(argv: Sequence[str]) -> int:
    if list(argv) == ["printers-web"]:
        return exit_status(printers_web)
    if len(argv) < 2 or argv[0] not in ("bake", "test"):
        return 2

    def execute() -> None:
        args = sandbox_args(argv[1])
        if not os.environ.get(sandbox.COMPOSED_IMAGE_PROJECT):
            raise ToolError("Hosted browser jobs require a private image project")
        if args[0] == "printers":
            os.environ["PRISM3D_E2E_PRINTERS_DIST"] = str(PRINTERS_DIST)
        if argv[0] == "bake":
            bake(args[0])
        elif sandbox.main([*args, *argv[2:]]):
            raise ToolError(f"Sandbox failed: {argv[1]}")

    return exit_status(execute)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

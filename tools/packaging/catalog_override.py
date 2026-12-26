"""Check that FILAMENT_CATALOG_REFERENCE reaches the catalog fetch. Builds the Dockerfile's catalog stage.

The build names catalog 4, a version 4 catalog that this Prism3D refuses, because a schema's first
catalog has no other of its schema to name. So the stage must fail, refusing that reference by
name; had the build argument not reached the fetch, it would have fetched, or refused, the pinned
one instead.
"""

import json
import re
import sys
import tempfile
from collections.abc import Sequence
from pathlib import Path

from tools.process import ROOT, ToolError, exit_status, run

PIN = ROOT / "docker" / "filament-catalog.Dockerfile"
OTHER = "ghcr.io/prism3d-app/filament-catalog:4"


def pinned_reference(dockerfile: str) -> str:
    """The catalog the pin file's FROM line names, without its digest."""
    for line in dockerfile.splitlines():
        match = re.fullmatch(r"FROM ([^@]*)@.*", line)
        if match:
            return match.group(1)
    raise ToolError(f"{PIN.name} pins no catalog by digest")


def refused_by_name(log: str, reference: str) -> bool:
    """Whether the build refused this reference for its schema version, on one line of its log."""
    return any(f"{reference} is " in line and "this Prism3D reads only version" in line for line in log.splitlines())


def check() -> None:
    pinned = pinned_reference(PIN.read_text())
    with tempfile.TemporaryDirectory() as out:
        catalog = Path(out) / "catalog"
        command = ["docker", "buildx", "build", "--target", "catalog", "--progress", "plain"]
        command += ["--build-arg", f"FILAMENT_CATALOG_REFERENCE={OTHER}", "--output", f"type=local,dest={catalog}", "."]
        build = run(command, cwd=ROOT, capture=True, check=False)
        if build.returncode == 0:
            fetched = json.loads((catalog / "catalog" / "manifest.json").read_text())["version"]
            raise ToolError(f"the catalog stage fetched {fetched}, which this Prism3D should refuse, for {OTHER}")
        log = build.stdout + build.stderr
        if not refused_by_name(log, OTHER):
            print(log, file=sys.stderr)
            raise ToolError(f"the catalog stage did not refuse {OTHER}, which FILAMENT_CATALOG_REFERENCE named")
    print(
        f"the catalog stage fetched {OTHER}, which FILAMENT_CATALOG_REFERENCE named, "
        f"not the pinned {pinned}, and refused its schema"
    )


def main(argv: Sequence[str]) -> int:
    if argv:
        print("Usage: python3 -m tools.packaging.catalog_override", file=sys.stderr)
        return 2
    return exit_status(check)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

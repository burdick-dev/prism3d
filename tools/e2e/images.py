"""Build each selected Compose image once and share it only within the current Actions run."""

import hashlib
import json
import os
import re
import sys
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any

from tools.e2e import hosted, sandbox
from tools.process import ROOT, ToolError, exit_status, run

# Keep targets sharing the Workshop binary in one Bake invocation. Projects and
# its standalone identity fixture compile independently, as does Filament.
GROUP = {
    "prism3d": "workshop",
    "workshop-schema": "workshop",
    "mocks": "workshop",
    "projects": "projects",
    "identity-host": "identity",
    "filament": "filament",
}


def groups(cells: Sequence[str]) -> list[str]:
    suites = (sandbox.SUITES[hosted.sandbox_args(cell)[0]] for cell in cells)
    return sorted({GROUP[service] for suite in suites for service in suite.prebuilt_services})


def project() -> str:
    # A failed-jobs rerun can reuse a successful producer from this same run and merge.
    return f"prism3d-e2e-images-{os.environ['GITHUB_RUN_ID']}-{os.environ['GITHUB_SHA']}"


def targets(name: str) -> dict[str, dict[str, Any]]:
    """Resolve the real Compose plan on both sides, including USB vs regular Workshop."""
    source = project()
    plan = json.loads(hosted.bake(name, source))
    builds: dict[str, dict[str, Any]] = plan["target"]
    if set(builds) != set(sandbox.SUITES[name].prebuilt_services):
        raise ToolError(f"Unexpected Compose build services for {name}")
    for service, target in builds.items():
        # Use a portable name across fresh runners, but never collapse differing
        # build arguments, stages, contexts, labels or other Compose overrides.
        portable = dict(target)
        for key in ("context", "dockerfile"):
            path = Path(portable[key])
            if path.is_absolute():
                portable[key] = str(path.relative_to(ROOT))
        identity = hashlib.sha256(json.dumps(portable, sort_keys=True).encode()).hexdigest()
        target["tags"] = [f"{source}-{service}:{identity}"]
    return builds


def build_plan(group: str, cells: Sequence[str]) -> dict[str, Any]:
    """Deduplicate the two engine plans and shared targets across releases."""
    selected = {}
    for name in sorted({hosted.sandbox_args(cell)[0] for cell in cells}):
        if not any(GROUP[service] == group for service in sandbox.SUITES[name].prebuilt_services):
            continue
        for service, target in targets(name).items():
            if GROUP[service] == group:
                selected[target["tags"][0]] = target
    if not selected:
        raise ToolError(f"No selected builds for {group}")
    builds = {f"image-{i}": target for i, target in enumerate(selected.values())}
    return {"group": {"default": {"targets": list(builds)}}, "target": builds}


def artifact_ids(cell: str, outputs: Mapping[str, str]) -> str:
    """Only the successful producer matrix can supply the immutable artifact IDs."""
    ids = [outputs.get(group, "") for group in groups([cell])]
    if not ids or len(set(ids)) != len(ids) or not all(re.fullmatch("[1-9][0-9]*", value) for value in ids):
        raise ToolError(f"Missing or invalid image producer evidence for {cell}")
    return ",".join(ids)


def restore(cell: str, directory: Path) -> None:
    expected = {f"{group}.tar" for group in groups([cell])}
    if not directory.is_dir() or directory.is_symlink() or {path.name for path in directory.iterdir()} != expected:
        raise ToolError(f"Expected just {sorted(expected)} for {cell}")
    builds = targets(hosted.sandbox_args(cell)[0])
    for name in sorted(expected):
        archive = directory / name
        if archive.is_symlink() or not archive.is_file():
            raise ToolError(f"Expected a regular image archive: {archive}")
        run(["docker", "image", "load", "--input", archive])
    # Only tags for the freshly resolved plan can become this sandbox's inputs.
    destination = os.environ[sandbox.COMPOSED_IMAGE_PROJECT]
    for service, target in builds.items():
        run(["docker", "tag", "--", target["tags"][0], f"{destination}-{service}"])


def execute(action: str, key: str) -> None:
    temp = Path(os.environ["RUNNER_TEMP"])
    plan = temp / "sandbox.json"
    if action == "plan":
        plan.write_text(json.dumps(build_plan(key, json.loads(os.environ["E2E_SUITES"]))))
    elif action == "save":
        tags = [target["tags"][0] for target in json.loads(plan.read_text())["target"].values()]
        run(["docker", "image", "save", "--output", temp / f"{key}.tar", *tags])
    elif action == "select":
        ids = artifact_ids(key, json.loads(os.environ["IMAGE_ARTIFACTS"]))
        with Path(os.environ["GITHUB_OUTPUT"]).open("a") as output:
            print(f"ids={ids}", file=output)
    elif action == "restore":
        restore(key, temp / "images")
    else:
        raise ToolError(f"Unknown sandbox image action: {action}")


def main(argv: Sequence[str]) -> int:
    if len(argv) != 2:
        return 2
    action, key = argv
    return exit_status(lambda: execute(action, key))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

"""Fetch the verified RWX Main push reports for the GitHub OIDC publisher."""

import json
import os
import re
import shutil
import sys
import tarfile
import time
from collections.abc import Mapping
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from tools.ci.coverage.codecov import read_settings
from tools.ci.coverage.owners import read_owners
from tools.ci.coverage.rwx import baseline
from tools.process import ToolError, exit_status, output, run

DEFINITION = ".rwx/benchmark.yml"
REPOSITORY = "prism3d-app/prism3d"
RWX_URL = "https://cloud.rwx.com/prism3d/runs/"
DISCOVERY_ATTEMPTS = 7
DISCOVERY_INTERVAL = 10


def push_sha(env: Mapping[str, str]) -> str:
    sha = env.get("GITHUB_SHA", "")
    if (
        env.get("GITHUB_EVENT_NAME") != "push"
        or env.get("GITHUB_REF") != "refs/heads/main"
        or env.get("GITHUB_REPOSITORY") != REPOSITORY
        or not re.fullmatch("[0-9a-f]{40}", sha)
        or output(["git", "rev-parse", "HEAD"]).strip() != sha
    ):
        raise ToolError("Expected the exact Prism3D main push checkout")
    if env.get("GITHUB_ACTIONS") == "true" and not env.get("RWX_ACCESS_TOKEN"):
        raise ToolError("Set RWX_ACCESS_TOKEN (run:read) in the main-coverage environment")
    return sha


def require_main_push(result: Mapping[str, Any], sha: str) -> None:
    """A PR also produces main-coverage. Never publish that or a CLI run."""
    expected = {
        "RepositorySlug": REPOSITORY,
        "Branch": "main",
        "DefinitionPath": DEFINITION,
        "Trigger": "github.push",
        "CommitSha": sha,
    }
    if result.get("TargetedTaskKeys") or any(result.get(key) != value for key, value in expected.items()):
        raise ToolError(f"RWX did not return the main push for {sha}")
    init = result.get("Init")
    if (
        not isinstance(init, dict)
        or init.get("pr-number") != "main"
        or init.get("merge-sha") != sha
        or init.get("head-sha") != sha
    ):
        raise ToolError(f"RWX Main inputs do not match the push for {sha}")


def assembled(result: Mapping[str, Any]) -> bool:
    """Accept cached producers, but require exactly one fresh assembly."""
    tasks = [task for task in result["Tasks"] if task["Key"] == "main-coverage"]
    if len(tasks) != 1:
        return False
    status: Mapping[str, object] = tasks[0]["Status"]
    return status.get("Result") == "succeeded" and status.get("FinishedSubStatus") == "executed"


def verified_run(text: str, sha: str) -> str:
    result = json.loads(text)
    if not isinstance(result, dict):
        raise ToolError("Expected one RWX result")
    require_main_push(result, sha)
    run_id = result.get("RunID")
    if not isinstance(run_id, str) or not re.fullmatch("[0-9a-f]{32}", run_id):
        raise ToolError("Invalid RWX run ID")
    if result["Status"]["Result"] != "succeeded" or not assembled(result):
        raise ToolError(f"Expected a successful RWX run and a fresh main-coverage task: {run_id}")
    return run_id


def wait_for_push(sha: str) -> str:
    # The two push webhooks can arrive in either order. Once discovered, the CLI
    # waits for that run; the job timeout bounds the wait even on a cold cache.
    command = [
        "rwx",
        "results",
        "--repo",
        REPOSITORY,
        "--branch",
        "main",
        "--commit",
        sha,
        "--definition",
        DEFINITION,
        "--wait",
        "--json",
    ]
    for attempt in range(DISCOVERY_ATTEMPTS):
        result = run(command, capture=True, check=False)
        if result.returncode == 0:
            return verified_run(result.stdout, sha)
        if "no run found" not in result.stderr or attempt + 1 == DISCOVERY_ATTEMPTS:
            break
        time.sleep(DISCOVERY_INTERVAL)
    # CLI errors can include signed URLs. Do not echo them to a public job log.
    raise ToolError(f"Cannot read successful RWX Main coverage for {sha}; check the push run and run:read access")


def unpack(archive: Path, root: Path) -> None:
    """Copy only expected regular files, never archive paths, permissions or links."""
    expected = {"commit", "checksums", *(f"reports/{flag}.lcov" for flag in read_owners())}
    root.mkdir()
    (root / "reports").mkdir()
    with tarfile.open(archive) as bundle:
        for entry in bundle:
            name = entry.name.removeprefix("./")
            if entry.isdir() and name in {".", "reports"}:
                continue
            if not entry.isfile() or name not in expected:
                raise ToolError("Unexpected or duplicate RWX coverage archive entry")
            expected.remove(name)
            source = bundle.extractfile(entry)
            if source is None:
                raise ToolError(f"Cannot read {name}")
            with source, (root / name).open("xb") as destination:
                shutil.copyfileobj(source, destination)
    if expected:
        raise ToolError(f"Missing RWX coverage files: {sorted(expected)}")


def collect(env: Mapping[str, str]) -> None:
    sha = push_sha(env)
    run_id = wait_for_push(sha)
    print(f"RWX Main coverage: {RWX_URL}{run_id} for {sha}", flush=True)
    with TemporaryDirectory() as directory:
        archive = Path(directory) / "owner-reports.tar"
        result = run(
            ["rwx", "artifacts", "download", run_id, "owner-reports", "--task", "main-coverage", "--output", archive],
            capture=True,
            check=False,
        )
        if result.returncode:
            raise ToolError(f"Could not download main-coverage/owner-reports from {run_id}")
        root = Path(env["RUNNER_TEMP"]) / "baseline"
        unpack(archive, root)
        baseline(root, sha, read_settings().ignore)


def main() -> None:
    try:
        collect(os.environ)
    except (OSError, tarfile.TarError, ValueError, KeyError, TypeError) as error:
        raise ToolError(f"Could not read RWX coverage evidence: {type(error).__name__}") from error


if __name__ == "__main__":
    sys.exit(exit_status(main))

"""Collect RWX's exact PR coverage as data for the trusted Codecov publisher."""

import json
import os
import re
import resource
import shutil
import sys
import tarfile
from collections.abc import Mapping, Sequence
from pathlib import Path
from tempfile import TemporaryDirectory
from time import monotonic, sleep

from tools.ci.coverage import codecov
from tools.ci.coverage.from_rwx import REPOSITORY, RWX_URL
from tools.ci.coverage.owners import Owner, read_owners, select
from tools.ci.coverage.reports import validated
from tools.ci.visual_review import evidence, github
from tools.ci.visual_review.github import MergeHead, PullHead, Target
from tools.process import ToolError, exit_status, output, run

WAIT_SECONDS = 45 * 60
POLL_SECONDS = 30
MAX_REPORT_BYTES = 256 * 1024 * 1024
SHA = re.compile(r"[0-9a-f]{40}")


def wait_for_run(requested: PullHead) -> Target | None:
    deadline = monotonic() + WAIT_SECONDS
    while github.current_head(requested.number) == requested.head:
        if (merge := github.current_merge(requested)) and (pr := evidence.target(merge)):
            return pr
        remaining = deadline - monotonic()
        if remaining <= 0:
            raise ToolError("Timed out waiting for this PR's RWX run; check RWX and retry PR coverage publication")
        sleep(min(POLL_SECONDS, remaining))
    return None


def tested_base(pr: Target, root: Path) -> str:
    receipt = evidence.download(pr, root, "selection", "merge")
    if receipt.stat().st_size > 256:
        raise ValueError
    merge, base, head = receipt.read_text(encoding="ascii").split()
    if merge != pr.merge or head != pr.head:
        raise ToolError("RWX tested an older merge; rerun RWX for the current PR merge before publishing coverage")
    if not SHA.fullmatch(base):
        raise ValueError
    # Check both parents against GitHub. The artifact isn't authoritative.
    commit = github.request(f"git/commits/{pr.merge}")
    if commit["sha"] != pr.merge or [parent["sha"] for parent in commit["parents"]] != [base, pr.head]:
        raise ValueError
    return base


def selection(pr: Target, root: Path) -> str:
    receipt = evidence.download(pr, root, "selection", "selection")
    if receipt.stat().st_size > 64 * 1024:
        raise ValueError
    (owners,) = [
        line.removeprefix("coverage-owners=")
        for line in receipt.read_text(encoding="utf-8").splitlines()
        if line.startswith("coverage-owners=")
    ]
    return owners


def copy_report(bundle: tarfile.TarFile, entry: tarfile.TarInfo, destination: Path) -> None:
    if entry.type not in (tarfile.REGTYPE, tarfile.AREGTYPE):
        raise ValueError
    source = bundle.extractfile(entry)
    if source is None:
        raise ValueError
    with source, destination.open("xb") as target:
        shutil.copyfileobj(source, target)


def unpack(archive: Path, root: Path, owners: Sequence[Owner]) -> None:
    """Copy only the selected LCOV files; never extract archive paths, links or permissions."""
    expected = {f"{owner.flag}.lcov" for owner in owners}
    root.mkdir()
    size = 0
    with tarfile.open(archive, mode="r|*") as bundle:
        for entry in bundle:
            name = entry.name.removeprefix("./")
            if entry.isdir() and name == ".":
                continue
            size += entry.size
            if name not in expected or size > MAX_REPORT_BYTES:
                raise ValueError
            expected.remove(name)
            copy_report(bundle, entry, root / name)
    if expected:
        raise ValueError
    validated(root, owners)


def collect(pr: Target, reports: Path) -> dict[str, str]:
    """Require a successful, non-targeted run and fresh coverage assembly and gate."""
    try:
        result = evidence.verified_run(pr)
        if result["Status"]["Result"] != "succeeded":
            raise ToolError("RWX did not succeed; retry it before publishing PR coverage")
        with TemporaryDirectory() as directory:
            root = Path(directory)
            base = tested_base(pr, root)
            flags = selection(pr, root)
            if json.loads(flags) == []:
                if any(task["Key"] in ("coverage", "coverage-gate") for task in result["Tasks"]):
                    raise ValueError
                print("RWX selected no PR coverage to publish")
                return {}
            for key in ("coverage", "coverage-gate"):
                evidence.require_task(result, key)
            configured = read_owners()
            archive = evidence.download(pr, root, "coverage", "owner-reports")
            try:
                owners = select(flags, configured)
                unpack(archive, reports, owners)
            except ToolError as error:
                # Validation can include raw report data. Never echo it.
                raise ToolError("Invalid RWX PR coverage reports; inspect coverage/owner-reports on RWX") from error
    except (OSError, tarfile.TarError, ValueError, KeyError, TypeError, OverflowError) as error:
        raise ToolError(
            "Invalid or missing RWX PR coverage evidence; inspect the linked run and its artifacts"
        ) from error

    if len(owners) < len(configured):
        codecov.wait_for_baseline(
            codecov.commits_endpoint(REPOSITORY), base, REPOSITORY, list(configured), codecov.http_get
        )
    return {"merge": pr.merge, "base": base, "owners": json.dumps([owner.flag for owner in owners])}


def write_outputs(env: Mapping[str, str], values: Mapping[str, str]) -> None:
    with Path(env["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as outputs:
        for key, value in values.items():
            print(f"{key}={value}", file=outputs)


def index_merge(pr: MergeHead, root: Path, env: Mapping[str, str]) -> None:
    """Give Codecov the tested tree's file list without checking out any PR files."""
    withheld = {"GITHUB_TOKEN", "ACTIONS_ID_TOKEN_REQUEST_TOKEN", "ACTIONS_ID_TOKEN_REQUEST_URL"}
    git_env = {key: value for key, value in env.items() if key not in withheld}
    git = ["git", "-C", str(root)]
    root.mkdir()
    run([*git, "init", "-q", "--template="], env=git_env)
    run(
        [
            *git,
            "fetch",
            "--depth=1",
            "--filter=blob:none",
            "--no-tags",
            f"https://github.com/{REPOSITORY}.git",
            f"refs/pull/{pr.number}/merge",
        ],
        env=git_env,
    )
    if output([*git, "rev-parse", "FETCH_HEAD"], env=git_env).strip() != pr.merge:
        raise ToolError("Could not index the tested merge for Codecov")
    run([*git, "read-tree", pr.merge], env=git_env)


def prepare(pr: MergeHead, env: Mapping[str, str]) -> str:
    base = env["PR_BASE"]
    if not SHA.fullmatch(base):
        raise ValueError
    network = Path(env["RUNNER_TEMP"]) / "pr-coverage-tree"
    index_merge(pr, network, env)
    return json.dumps(
        {
            "merge": pr.merge,
            "base": base,
            "head": pr.head,
            "number": str(pr.number),
            "branch": f"pr{pr.number}:main",
            "network": str(network),
        }
    )


def discover(env: Mapping[str, str]) -> None:
    event = json.loads(Path(env["GITHUB_EVENT_PATH"]).read_text())
    if target := github.discover(env["GITHUB_EVENT_NAME"], event):
        number, head = target
        if not SHA.fullmatch(head):
            raise ValueError
        write_outputs(env, {"number": str(number), "head": head})


def pull_head(env: Mapping[str, str]) -> PullHead:
    pr = PullHead(int(env["PR_NUMBER"]), env["PR_HEAD"])
    if pr.number <= 0 or not SHA.fullmatch(pr.head):
        raise ValueError
    return pr


def collect_request(env: Mapping[str, str]) -> None:
    if not env.get("RWX_ACCESS_TOKEN"):
        raise ToolError("Set RWX_ACCESS_TOKEN (run:read) in the main-coverage environment")
    resource.setrlimit(resource.RLIMIT_FSIZE, (MAX_REPORT_BYTES, MAX_REPORT_BYTES))
    if target := wait_for_run(pull_head(env)):
        print(f"PR #{target.number} RWX coverage: {RWX_URL}{target.run_id} for merge {target.merge}", flush=True)
        write_outputs(env, collect(target, Path(env["RUNNER_TEMP"]) / "pr-coverage"))


def current(env: Mapping[str, str], *, index: bool) -> None:
    pr = pull_head(env)
    expected = MergeHead(pr.number, pr.head, env["PR_MERGE"])
    if github.current_merge(pr) != expected:
        print("The PR closed or its tested merge changed; not publishing stale coverage")
    elif index:
        write_outputs(env, {"target": prepare(expected, env)})
    else:
        write_outputs(env, {"current": "yes"})


def execute(command: str, env: Mapping[str, str]) -> None:
    if (env.get("GITHUB_REPOSITORY"), env.get("GITHUB_REF")) != (REPOSITORY, "refs/heads/main"):
        raise ToolError("PR coverage publication requires the trusted main workflow")
    match command:
        case "discover":
            discover(env)
        case "collect":
            collect_request(env)
        case "prepare" | "current":
            current(env, index=command == "prepare")
        case _:
            raise ToolError("Expected discover, collect, prepare, or current")


def main() -> None:
    try:
        (command,) = sys.argv[1:]
        execute(command, os.environ)
    except (OSError, ValueError, KeyError, TypeError) as error:
        raise ToolError(f"Could not read trusted PR coverage inputs: {type(error).__name__}") from error


if __name__ == "__main__":
    sys.exit(exit_status(main))

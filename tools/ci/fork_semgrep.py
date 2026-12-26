"""Scan fork source as data and publish the required check from trusted main jobs."""

import os
import re
import sys
from collections.abc import Mapping, Sequence
from enum import StrEnum
from pathlib import Path

from tools.ci.coverage.from_rwx import REPOSITORY
from tools.ci.visual_review import github
from tools.ci.visual_review.github import MergeHead, PullHead
from tools.process import ToolError, exit_status, output, run

CHECK = "semgrep/ci"


class Rejection(StrEnum):
    TOKEN = "the AppSec Platform token is missing"
    CHECKOUT = "the merge checkout does not match the requested pull request head"
    SYMLINK = "the scan tree must not contain symbolic links"
    CONTEXT = "expected a trusted main workflow"
    TARGET = "expected an exact pull request number and head SHA"
    MERGE = "expected an exact tested merge SHA"


class ScanRejectionError(ToolError):
    def __init__(self, reason: Rejection) -> None:
        self.reason = reason
        super().__init__(f"Fork Semgrep: {reason}")


def fetch(pr: PullHead, source: Path) -> None:
    source.mkdir()
    run(["git", "init", "--quiet"], cwd=source)
    origin, ref = f"https://github.com/{REPOSITORY}.git", f"refs/pull/{pr.number}/merge"
    run(["git", "fetch", "--depth=2", "--no-tags", origin, ref], cwd=source)
    run(["git", "checkout", "--detach", "FETCH_HEAD"], cwd=source)


def scan(pr: PullHead, source: Path, env: Mapping[str, str]) -> None:
    scan_env = dict(env)
    token = scan_env.pop("SEMGREP_APP_TOKEN", "")
    commit = output(["git", "rev-list", "--parents", "-n", "1", "HEAD"], cwd=source, env=scan_env).split()
    if len(commit) != 3 or commit[2] != pr.head:
        raise ScanRejectionError(Rejection.CHECKOUT)
    # Once the checkout is identified, policy failures can report against that exact merge.
    with Path(env["GITHUB_OUTPUT"]).open("a") as outputs:
        print(f"merge={commit[0]}", file=outputs)
    if not token:
        raise ScanRejectionError(Rejection.TOKEN)
    modes = output(["git", "ls-tree", "-r", "-z", "--format=%(objectmode)", "HEAD"], cwd=source, env=scan_env)
    if "120000" in modes.split("\0"):
        raise ScanRejectionError(Rejection.SYMLINK)
    # No dependency installation, local builds, checkout hooks or PR tooling. The pinned scanner
    # reads source and lockfiles. Give it the tested first parent, not a moving main ref.
    run(
        ["semgrep", "ci", "--code", "--supply-chain", "--no-suppress-errors", "--baseline-commit", commit[1]],
        cwd=source,
        env=scan_env
        | {
            "SEMGREP_APP_TOKEN": token,
            "SEMGREP_COMMIT": pr.head,
            "SEMGREP_PR_ID": str(pr.number),
            "SEMGREP_BRANCH": f"refs/pull/{pr.number}/merge",
        },
    )


def publish(pr: MergeHead, result: str) -> None:
    if github.current_merge(pr) != pr:
        return
    conclusion = "success" if result == "success" else "failure"
    summary = (
        "The trusted Semgrep Code and Supply Chain scan passed."
        if conclusion == "success"
        else "The trusted Semgrep scan did not pass. See the Semgrep fork review workflow for details."
    )
    github.publish_check(pr, CHECK, conclusion, CHECK, summary)


def dispatch(command: str, env: Mapping[str, str]) -> None:
    if (env.get("GITHUB_REPOSITORY"), env.get("GITHUB_REF"), env.get("GITHUB_EVENT_NAME")) != (
        REPOSITORY,
        "refs/heads/main",
        "workflow_run",
    ):
        raise ScanRejectionError(Rejection.CONTEXT)
    number, head = env.get("PR_NUMBER", ""), env.get("PR_HEAD", "")
    if not re.fullmatch("[1-9][0-9]*", number) or not re.fullmatch("[0-9a-f]{40}", head):
        raise ScanRejectionError(Rejection.TARGET)
    pr = PullHead(int(number), head)
    if command == "fetch":
        fetch(pr, Path("fork-source"))
    elif command == "scan":
        scan(pr, Path("fork-source"), env)
    else:
        merge = env.get("PR_MERGE", "")
        if not re.fullmatch("[0-9a-f]{40}", merge):
            raise ScanRejectionError(Rejection.MERGE)
        publish(MergeHead(pr.number, pr.head, merge), env.get("SCAN_RESULT", ""))


def main(argv: Sequence[str]) -> int:
    if len(argv) != 1 or argv[0] not in {"fetch", "scan", "publish"}:
        return 2
    return exit_status(lambda: dispatch(argv[0], os.environ))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

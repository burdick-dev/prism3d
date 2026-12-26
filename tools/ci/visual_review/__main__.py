"""Read GitHub and RWX, then publish the visual review from the trusted main workflow only."""

import json
import os
import re
import resource
import sys
from collections.abc import Sequence
from pathlib import Path
from time import monotonic, sleep

from tools.ci.coverage.from_rwx import REPOSITORY
from tools.ci.visual_review import comment, evidence, github
from tools.ci.visual_review.github import PullHead
from tools.ci.visual_review.report import MAX_ARCHIVE
from tools.process import ToolError

WAIT_SECONDS = 45 * 60
POLL_SECONDS = 30


def discover(name: str, event: github.Document) -> tuple[int, str] | None:
    if name == "workflow_run":
        run = event["workflow_run"]
        if (run["event"], run["conclusion"]) != ("pull_request", "success"):
            return None
        head = run["head_sha"]
        if number := github.for_head(head, run["head_branch"], run["head_repository"]["full_name"]):
            return number, head
        return None
    if name == "workflow_dispatch":
        raw = event["inputs"]["pr_number"]
        if not re.fullmatch("[1-9][0-9]*", raw):
            raise ToolError("Visual review: enter a pull request number")
        number = int(raw)
        if head := github.current_head(number):
            return number, head
        raise ToolError("Visual review: expected an open PR to main")
    raise ToolError("Visual review: unexpected workflow event")


def publish(number: int, head: str) -> None:
    deadline = monotonic() + WAIT_SECONDS
    requested = PullHead(number, head)
    # RWX starts independently. An older workflow must never adopt a newer PR head.
    while github.current_head(number) == head:
        merge = github.current_merge(requested)
        if merge and (pr := evidence.target(merge)):
            entries = github.comments(number)
            review = evidence.review(pr, comment.intended(entries))
            if evidence.target(merge) == pr and github.publish(
                pr, review, comment.body(pr, review), github.existing(entries)
            ):
                return
        remaining = deadline - monotonic()
        if remaining <= 0:
            raise ToolError(
                "Visual review: timed out waiting for a verifiable RWX result for this PR; "
                "check that RWX finished and the run metadata is readable before rerunning the reviewer"
            )
        sleep(min(POLL_SECONDS, remaining))


def dispatch(argv: Sequence[str]) -> int:
    if argv == ["discover"]:
        event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
        if target := discover(os.environ["GITHUB_EVENT_NAME"], event):
            number, head = target
            with Path(os.environ["GITHUB_OUTPUT"]).open("a") as destination:
                print(f"number={number}", file=destination)
                print(f"head={head}", file=destination)
        return 0
    if argv == ["publish"]:
        resource.setrlimit(resource.RLIMIT_FSIZE, (MAX_ARCHIVE, MAX_ARCHIVE))
        publish(int(os.environ["PR_NUMBER"]), os.environ["PR_HEAD"])
        return 0
    return 2


def main(argv: Sequence[str]) -> int:
    try:
        if (os.environ["GITHUB_REPOSITORY"], os.environ["GITHUB_REF"]) != (REPOSITORY, "refs/heads/main"):
            raise ToolError("Visual review: expected a trusted main workflow")
        return dispatch(argv)
    except ToolError as error:
        # Only trusted workflow guards and GitHub HTTP failures reach here.
        # Artifact errors are handled separately, without printing PR text.
        print(error, file=sys.stderr)
        return 1
    except evidence.INVALID as error:
        print(f"Visual review: {type(error).__name__} processing GitHub event or publication", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

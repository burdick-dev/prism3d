"""Read GitHub and RWX, then publish the visual review from the trusted main workflow only."""

import json
import os
import resource
import sys
from collections.abc import Sequence
from pathlib import Path

from tools.ci.coverage.from_rwx import REPOSITORY
from tools.ci.visual_review import comment, evidence, github
from tools.ci.visual_review.report import MAX_ARCHIVE
from tools.process import ToolError


def discover(event: github.Document) -> int | None:
    if "issue" not in event:
        return github.for_head(event["sha"])
    if "pull_request" not in event["issue"] or not comment.reply(event["comment"]):
        return None
    if not comment.writer(event["comment"]["user"]["login"]):
        return None
    return int(event["issue"]["number"])


def publish(number: int) -> None:
    if pr := github.target(number):
        entries = github.comments(number)
        review = evidence.review(pr, comment.intended(entries))
        github.publish(pr, review, comment.body(pr, review), github.existing(entries))


def dispatch(argv: Sequence[str]) -> int:
    if argv == ["discover"]:
        event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
        if number := discover(event):
            with Path(os.environ["GITHUB_OUTPUT"]).open("a") as destination:
                print(f"number={number}", file=destination)
        return 0
    if argv == ["publish"]:
        resource.setrlimit(resource.RLIMIT_FSIZE, (MAX_ARCHIVE, MAX_ARCHIVE))
        publish(int(os.environ["PR_NUMBER"]))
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

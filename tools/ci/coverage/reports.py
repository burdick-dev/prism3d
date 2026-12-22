"""Check the selected LCOV reports before any is uploaded, and send them to Repowise.

`validate` fails unless at least one report is selected and every selected one has line data.
`repowise` uploads the reports that exist. A failed upload warns and does not fail the job.
"""

import os
import re
import sys
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path

from tools.repowise import Reply, post_form, request_token

ENDPOINT = "https://api.repowise.dev/ci/coverage"
LINE_DATA = re.compile(r"^DA:[0-9]", re.MULTILINE)


@dataclass(frozen=True)
class NoneSelected:
    """Neither the Rust nor the web report was selected."""


@dataclass(frozen=True)
class WithoutLineData:
    """A selected report that is missing or records no line."""

    path: Path


def selected(env: Mapping[str, str]) -> list[Path]:
    """List the reports this run selected. An unselected report is an empty variable."""
    return [Path(env[name]) for name in ("RUST_REPORT", "WEB_REPORT") if env.get(name)]


def problems(reports: Sequence[Path]) -> list[NoneSelected | WithoutLineData]:
    """Find what stops the upload. Every selected report is checked before any is sent."""
    if not reports:
        return [NoneSelected()]
    return [WithoutLineData(path) for path in reports if not path.is_file() or not LINE_DATA.search(path.read_text())]


def form_fields(env: Mapping[str, str]) -> dict[str, str]:
    """Describe the run the reports came from."""
    return {
        "repository": env["GITHUB_REPOSITORY"],
        "head_sha": env["HEAD_SHA"],
        "pr_number": env.get("PR_NUMBER", ""),
        "event": env["GITHUB_EVENT_NAME"],
        "run_url": env["RUN_URL"],
        "workspace": env["GITHUB_WORKSPACE"],
    }


def send_to_repowise(
    env: Mapping[str, str],
    token: Callable[[], str | None],
    post: Callable[[Mapping[str, str], Sequence[tuple[str, Path]], str | None], Reply],
) -> bool:
    """Upload the reports that exist, with a token when the job can get one. True when Repowise took them."""
    files = [("report", path) for path in selected(env) if path.is_file()]
    reply = post(form_fields(env), files, token())
    return reply.status is not None and 200 <= reply.status < 300


def main(argv: Sequence[str]) -> int:
    """Run `validate` or `repowise` on the reports named by RUST_REPORT and WEB_REPORT."""
    env = os.environ
    if list(argv) == ["validate"]:
        found = problems(selected(env))
        for problem in found:
            if isinstance(problem, NoneSelected):
                print("::error::No coverage reports selected")
            else:
                print(f"::error::Missing or empty LCOV report: {problem.path}")
        return 1 if found else 0
    if list(argv) == ["repowise"]:

        def post(fields: Mapping[str, str], files: Sequence[tuple[str, Path]], bearer: str | None) -> Reply:
            reply = post_form(ENDPOINT, fields, files, bearer, timeout=60)
            print(reply.body)
            return reply

        if not send_to_repowise(env, lambda: request_token(env), post):
            print("::warning::Repowise: coverage upload failed; see the message above.")
        return 0
    print("usage: python3 -m tools.ci.coverage.reports validate|repowise", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

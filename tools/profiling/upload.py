"""Send one measurement to Repowise using GitHub OIDC. This contacts api.repowise.dev.

The evidence and its description come from the environment, as the composite action sets them.
"""

import json
import os
import sys
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from enum import Enum
from pathlib import Path

from tools.repowise import Reply, post_form, request_token

ENDPOINT = "https://api.repowise.dev/ci/evidence"


class Outcome(Enum):
    """How an upload ended."""

    ACCEPTED = "accepted"
    NO_EVIDENCE = "no evidence file found"
    NO_TOKEN = "could not obtain a GitHub OIDC token"
    REQUEST_FAILED = "evidence request failed"
    NOT_ACCEPTED = "evidence was not accepted"


@dataclass(frozen=True)
class Result:
    """The outcome, with the answer when the request was sent."""

    outcome: Outcome
    reply: Reply | None = None


def form_fields(env: Mapping[str, str]) -> dict[str, str]:
    """Describe the measurement. A profile names its clock; a benchmark has none to name."""
    fields = {"input_format": env["INPUT_FORMAT"]}
    if env.get("VALUE_KIND"):
        fields["value_kind"] = env["VALUE_KIND"]
    fields.update(
        repository=env["GITHUB_REPOSITORY"],
        commit=env["GITHUB_SHA"],
        workload=env["WORKLOAD"],
        environment="linux-ci",
        checkout_root=env["GITHUB_WORKSPACE"],
    )
    fields["class"] = env["CLASS"]
    return fields


def acceptance(reply: Reply) -> dict[str, object] | None:
    """Return the answer when it is HTTP 202 with exactly one JSON object whose status is accepted."""
    if reply.status != 202:
        return None
    try:
        answer = json.loads(reply.body)
    except ValueError:
        return None
    if not isinstance(answer, dict) or answer.get("status") != "accepted":
        return None
    return answer


def upload(
    env: Mapping[str, str],
    token: Callable[[], str | None],
    send: Callable[[Path, Mapping[str, str], str], Reply],
) -> Result:
    """Upload the evidence file. Nothing is sent without a non-empty file and a token."""
    evidence = Path(env["EVIDENCE"])
    if not evidence.is_file() or evidence.stat().st_size == 0:
        return Result(Outcome.NO_EVIDENCE)
    bearer = token()
    if not bearer:
        return Result(Outcome.NO_TOKEN)
    reply = send(evidence, form_fields(env), bearer)
    if reply.status is None:
        return Result(Outcome.REQUEST_FAILED, reply)
    if acceptance(reply) is None:
        return Result(Outcome.NOT_ACCEPTED, reply)
    return Result(Outcome.ACCEPTED, reply)


def post(evidence: Path, fields: Mapping[str, str], bearer: str) -> Reply:
    """Send the form with the evidence file attached."""
    return post_form(ENDPOINT, fields, [("evidence", evidence)], bearer, timeout=120)


def report(result: Result, evidence: str) -> list[str]:
    """Write what the workflow log shows: one error command, and the answer as data, not as commands."""
    reply = result.reply
    if result.outcome is Outcome.ACCEPTED and reply is not None:
        answer = acceptance(reply) or {}
        shown = {"status": answer.get("status"), "details_url": answer.get("details_url")}
        return [json.dumps(shown, separators=(",", ":"))]
    if result.outcome is Outcome.NO_EVIDENCE:
        return [f"::error::Repowise: no evidence file found at: {evidence}"]
    if result.outcome is Outcome.NO_TOKEN:
        return ["::error::Repowise: could not obtain a GitHub OIDC token."]
    if result.outcome is Outcome.REQUEST_FAILED or reply is None:
        return ["::error::Repowise: evidence request failed (HTTP unknown)."]
    return [f"::error::Repowise: evidence was not accepted (HTTP {reply.status}).", json.dumps(reply.body)]


def main(argv: Sequence[str]) -> int:
    """Upload the measurement the environment describes and fail unless Repowise accepts it."""
    del argv
    result = upload(os.environ, lambda: request_token(os.environ), post)
    print("\n".join(report(result, os.environ["EVIDENCE"])))
    return 0 if result.outcome is Outcome.ACCEPTED else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

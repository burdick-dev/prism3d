"""Read GitHub metadata and publish a PR comment and advisory check via the Actions app."""

import json
import os
import re
from collections.abc import Iterator
from dataclasses import dataclass
from http.client import HTTPSConnection
from typing import Any
from urllib.parse import quote

from tools.ci.coverage.from_rwx import REPOSITORY, RWX_URL
from tools.ci.visual_review.rules import Review
from tools.process import ToolError

Document = dict[str, Any]
MAX_RESPONSE = 8 * 1024 * 1024
CHECK = "Visual review"
PUBLISHED = "Visual review published"
MARKER = "<!-- prism3d-visual-review -->"


def send(path: str, method: str = "GET", payload: Document | None = None) -> Document | list[Document]:
    return api(f"/repos/{REPOSITORY}/{path}", method, payload)


def api(path: str, method: str, payload: Document | None) -> Document | list[Document]:
    """Fixed host, no redirects. Neither response bodies nor headers belong in job logs."""
    connection = HTTPSConnection("api.github.com", timeout=20)
    headers = {
        "Authorization": f"Bearer {os.environ['GITHUB_TOKEN']}",
        "User-Agent": "prism3d-visual-review",
        "Content-Type": "application/json",
    }
    try:
        connection.request(method, path, json.dumps(payload) if payload else None, headers)
        response = connection.getresponse()
        data = response.read(MAX_RESPONSE + 1)
        if response.status not in (200, 201) or len(data) > MAX_RESPONSE:
            raise ToolError(f"Visual review: GitHub {method} failed or exceeded size limit ({response.status})")
        result: Document | list[Document] = json.loads(data)
        return result
    finally:
        connection.close()


def request(path: str) -> Document:
    result = send(path)
    if not isinstance(result, dict):
        raise ValueError
    return result


def listing(path: str) -> list[Document]:
    result = send(path)
    if not isinstance(result, list):
        raise ValueError
    return result


def eligible(pr: Document) -> bool:
    return pr["state"] == "open" and pr["base"]["ref"] == "main" and pr["head"]["repo"] is not None


def for_head(head: str, branch: str, repository: str) -> int | None:
    if not re.fullmatch("[0-9a-f]{40}", head):
        return None
    pulls = listing(f"commits/{head}/pulls?per_page=100")
    numbers = [
        int(pr["number"])
        for pr in pulls
        if eligible(pr)
        and (pr["head"]["sha"], pr["head"]["ref"], pr["head"]["repo"]["full_name"]) == (head, branch, repository)
    ]
    return numbers[0] if len(numbers) == 1 else None


def current_head(number: int) -> str | None:
    pr = request(f"pulls/{number}")
    return str(pr["head"]["sha"]) if eligible(pr) else None


def discover(name: str, event: Document) -> tuple[int, str] | None:
    """Identify the current PR from the unprivileged signal, or a maintainer's retry."""
    if name == "workflow_run":
        run = event["workflow_run"]
        if (run["event"], run["conclusion"]) != ("pull_request", "success") or not run["head_repository"]:
            return None
        head = run["head_sha"]
        if number := for_head(head, run["head_branch"], run["head_repository"]["full_name"]):
            return number, head
        return None
    if name == "workflow_dispatch":
        raw = event["inputs"]["pr_number"]
        if not re.fullmatch("[1-9][0-9]*", raw):
            raise ToolError("Enter a pull request number")
        number = int(raw)
        if head := current_head(number):
            return number, head
        raise ToolError("Expected an open PR to main")
    raise ToolError("Unexpected PR review workflow event")


@dataclass(frozen=True)
class PullHead:
    number: int
    head: str


@dataclass(frozen=True)
class MergeHead(PullHead):
    merge: str


def current_merge(pr: PullHead) -> MergeHead | None:
    data = request(f"pulls/{pr.number}")
    sha = data["merge_commit_sha"]
    if (
        eligible(data)
        and data["head"]["sha"] == pr.head
        and data["mergeable"] is True
        and isinstance(sha, str)
        and re.fullmatch("[0-9a-f]{40}", sha)
    ):
        return MergeHead(pr.number, pr.head, sha)
    return None


@dataclass(frozen=True)
class Target(MergeHead):
    run_id: str


def linked(pr: Target) -> Document:
    """Use GitHub's Development links, not arbitrary URLs or mentions in the description."""
    query = """
        query($owner:String!, $name:String!, $number:Int!) {
          repository(owner:$owner,name:$name) {
            pullRequest(number:$number) {
              headRefOid body
              closingIssuesReferences(first:2) { totalCount nodes { number repository { nameWithOwner } } }
            }
          }
        }
    """
    owner, name = REPOSITORY.split("/")
    variables = {"owner": owner, "name": name, "number": pr.number}
    data = api("/graphql", "POST", {"query": query, "variables": variables})
    if not isinstance(data, dict) or data.get("errors"):
        raise ValueError
    pull: Document = data["data"]["repository"]["pullRequest"]
    if pull["headRefOid"] != pr.head:
        raise ValueError
    return pull


def statuses(head: str) -> Iterator[Document]:
    for page in range(1, 11):
        batch = listing(f"commits/{head}/statuses?per_page=100&page={page}")
        yield from batch
        if len(batch) < 100:
            return
    raise ToolError("Visual review: too many commit statuses to identify the RWX run safely")


def candidates(pr: MergeHead) -> Iterator[tuple[Target, bool]]:
    seen: set[str] = set()
    for status in statuses(pr.head):
        if (status["context"], status["creator"]["login"]) != ("RWX: Prism3D", "rwx-integration[bot]"):
            continue
        match = re.fullmatch(re.escape(RWX_URL) + "([0-9a-f]{32})", status["target_url"] or "")
        if match is None:
            return  # Cannot tell whether this status supersedes an older run for this PR.
        run_id = match[1]
        if run_id in seen:
            continue
        seen.add(run_id)
        yield Target(pr.number, pr.head, pr.merge, run_id), status["state"] in ("success", "failure", "error")


def comments(number: int) -> list[Document]:
    entries: list[Document] = []
    for page in range(1, 11):
        batch = listing(f"issues/{number}/comments?per_page=100&page={page}")
        entries.extend(batch)
        if len(batch) < 100:
            return entries
    raise ToolError("Visual review: too many comments to identify the existing review safely")


def existing(entries: list[Document]) -> int | None:
    for entry in entries:
        if entry["user"]["login"] == "github-actions[bot]" and entry["body"].startswith(MARKER):
            return int(entry["id"])
    return None


def publish_check(pr: MergeHead, name: str, conclusion: str, title: str, summary: str) -> None:
    check_id = f"{name.lower().replace(' ', '-')}-{pr.number}"
    runs = request(f"commits/{pr.merge}/check-runs?check_name={quote(name)}&filter=all&per_page=100")
    payload = {
        "name": name,
        "external_id": check_id,
        "status": "completed",
        "conclusion": conclusion,
        "output": {"title": title, "summary": summary},
    }
    for check in runs["check_runs"]:
        if check["app"]["slug"] == "github-actions" and check["external_id"] == check_id:
            send(f"check-runs/{int(check['id'])}", "PATCH", payload)
            return
    send("check-runs", "POST", payload | {"head_sha": pr.merge})


def publish(pr: Target, review: Review, body: str, comment: int | None) -> bool:
    merge = MergeHead(pr.number, pr.head, pr.merge)
    if current_merge(pr) != merge:
        return False
    publish_check(pr, CHECK, review.verdict.value, f"{CHECK}: {review.verdict.name.lower()}", body)
    message = {"body": f"{MARKER}\n{body}"}
    if comment:
        send(f"issues/comments/{comment}", "PATCH", message)
    else:
        send(f"issues/{pr.number}/comments", "POST", message)
    if current_merge(pr) != merge:
        return False
    publish_check(pr, PUBLISHED, "success", PUBLISHED, "See the advisory Visual review check and PR comment.")
    return True

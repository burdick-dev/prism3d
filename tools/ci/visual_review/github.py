"""Read GitHub metadata and publish a PR comment and advisory check via the Actions app."""

import json
import os
import re
from dataclasses import dataclass
from http.client import HTTPSConnection
from typing import Any

from tools.ci.coverage.from_rwx import REPOSITORY
from tools.ci.visual_review.rules import Review
from tools.process import ToolError

Document = dict[str, Any]
MAX_RESPONSE = 8 * 1024 * 1024
RWX_URL = "https://cloud.rwx.com/cloudscape/runs/"
CHECK = "Visual review"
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
    return (
        pr["state"] == "open"
        and pr["base"]["ref"] == "main"
        and (pr["head"]["repo"] or {}).get("full_name") == REPOSITORY
    )


def for_head(head: str) -> int | None:
    if not re.fullmatch("[0-9a-f]{40}", head):
        return None
    pulls = listing(f"commits/{head}/pulls?per_page=100")
    numbers = [int(pr["number"]) for pr in pulls if eligible(pr) and pr["head"]["sha"] == head]
    return numbers[0] if len(numbers) == 1 else None


@dataclass(frozen=True)
class Target:
    number: int
    head: str
    run_id: str


def linked(pr: Target) -> Document:
    """Use GitHub's Development links, not arbitrary URLs or mentions in the description."""
    query = """
        query($number:Int!) {
          repository(owner:"burdick-dev",name:"prism3d") {
            pullRequest(number:$number) {
              headRefOid body
              closingIssuesReferences(first:2) { totalCount nodes { number repository { nameWithOwner } } }
            }
          }
        }
    """
    data = api("/graphql", "POST", {"query": query, "variables": {"number": pr.number}})
    if not isinstance(data, dict) or data.get("errors"):
        raise ValueError
    pull: Document = data["data"]["repository"]["pullRequest"]
    if pull["headRefOid"] != pr.head:
        raise ValueError
    return pull


def target(number: int) -> Target | None:
    pr = request(f"pulls/{number}")
    if not eligible(pr):
        return None
    head = pr["head"]["sha"]
    statuses = listing(f"commits/{head}/statuses?per_page=100")
    for status in statuses:  # Newest first: never fall back past an in-progress retry.
        if status["context"] == "RWX: Prism3D" and status["creator"]["login"] == "rwx-integration[bot]":
            return completed(number, head, status)
    return None


def completed(number: int, head: str, status: Document) -> Target | None:
    if status["state"] not in ("success", "failure", "error"):
        return None
    match = re.fullmatch(re.escape(RWX_URL) + "([0-9a-f]{32})", status["target_url"] or "")
    return Target(number, head, match[1] if match else "")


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


def publish_check(pr: Target, review: Review, body: str) -> None:
    check_id = f"visual-review-{pr.number}"
    runs = request(f"commits/{pr.head}/check-runs?check_name=Visual%20review&filter=all&per_page=100")
    payload = {
        "name": CHECK,
        "external_id": check_id,
        "status": "completed",
        "conclusion": review.verdict.value,
        "output": {"title": f"{CHECK}: {review.verdict.name.lower()}", "summary": body},
    }
    for check in runs["check_runs"]:
        if check["app"]["slug"] == "github-actions" and check["external_id"] == check_id:
            send(f"check-runs/{int(check['id'])}", "PATCH", payload)
            return
    send("check-runs", "POST", payload | {"head_sha": pr.head})


def publish(pr: Target, review: Review, body: str, comment: int | None) -> None:
    if target(pr.number) != pr:
        return
    publish_check(pr, review, body)
    message = {"body": f"{MARKER}\n{body}"}
    if comment:
        send(f"issues/comments/{comment}", "PATCH", message)
    else:
        send(f"issues/{pr.number}/comments", "POST", message)

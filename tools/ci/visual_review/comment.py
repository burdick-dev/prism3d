"""Check GitHub collaborators' intended replies and format the bounded review."""

import re
from functools import lru_cache
from http.client import HTTPException

from tools.ci.visual_review import github
from tools.ci.visual_review.github import RWX_URL, Document, Target
from tools.ci.visual_review.rules import Finding, Reason, Review
from tools.process import ToolError

COMMAND = "/visual intended "
MAX_BODY = 60_000


def reply(entry: Document) -> str | None:
    if entry["user"]["type"] != "User":
        return None
    match = re.fullmatch(re.escape(COMMAND) + "([a-f0-9]{16})", entry["body"].strip())
    return match[1] if match else None


def writer(login: str) -> bool:
    if not re.fullmatch(r"[A-Za-z0-9-]{1,39}", login):
        return False
    try:
        user = github.request(f"collaborators/{login}/permission")
        return user["permission"] in ("admin", "write")
    except (ToolError, OSError, HTTPException, ValueError):
        return False


def intended(entries: list[Document]) -> dict[str, str]:
    allowed = lru_cache(maxsize=None)(writer)
    result = {}
    for entry in entries:
        if key := reply(entry):
            login = entry["user"]["login"]
            if allowed(login):
                result[key] = login
    return result


def literal(value: str) -> str:
    """Only printable ASCII inside one code span, never a delimiter or HTML."""
    safe = re.sub(r"[^ -~]|[`<>]", "?", value)
    return f"`{safe[:70]}`"


def describe(item: Finding) -> str:
    change = item.change
    if change.element:
        label = literal(f"{change.element} {change.name}")
        detail = f"{label} {literal(change.before)} → {literal(change.after)}"
    else:
        detail = "Only the picture changed"
    evidence = " " + literal(item.evidence) if item.evidence else ""
    advice = f"; {item.advice.value}" if item.advice else ""
    command = f" — `{COMMAND}{change.key}`" if item.reason is Reason.UNEXPLAINED else ""
    return f"- {detail}: **{item.reason.value}**{evidence}{advice}{command}"


def summary(review: Review) -> str:
    if review.note:
        return review.note.value
    if not review.findings:
        return "No visual changes in the captured screens."
    count = f"{len(review.findings)} visual changes."
    if any(item.reason is Reason.UNEXPLAINED for item in review.findings):
        return f"{count} With write access, post a command below on its own to mark that change intended."
    return count


def body(pr: Target, review: Review) -> str:
    link = RWX_URL + pr.run_id
    text = f"## Visual review: {review.verdict.name.lower()}\n\nHead `{pr.head}`. Advisory only.\n\n{summary(review)}\n"
    if review.findings:
        text += (
            f"\nImage links open the [RWX run]({link}). Download `visual-report` while retained:\n"
            f"\n`rwx artifacts download {pr.run_id} --task visual-report visual-report "
            "--auto-extract --output visual-report`\n"
        )
    previous = ""
    for item in review.findings:
        path = f"{item.change.screen}/{item.change.profile}.png"
        if path != previous:
            text += f"\n[Before `before/{path}`]({link}) · [After `after/{path}`]({link})\n\n"
            previous = path
        text += describe(item) + "\n"
        if len(text.encode()) > MAX_BODY:
            return text + "\nRemaining changes omitted. The verdict covers the full report."
    return text

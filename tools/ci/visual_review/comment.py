"""Check GitHub collaborators' intended replies and format the bounded review."""

import re
from collections import Counter
from functools import lru_cache
from http.client import HTTPException

from tools.ci.coverage.from_rwx import RWX_URL
from tools.ci.visual_review import github
from tools.ci.visual_review.github import Document, Target
from tools.ci.visual_review.rules import Finding, Reason, Review, Verdict
from tools.process import ToolError

COMMAND = "/visual intended "
MAX_BODY = 60_000
CIRCLE = {Verdict.FAIL: "🔴", Verdict.NEUTRAL: "🟡", Verdict.PASS: "🟢"}
PRIORITY = {verdict: index for index, verdict in enumerate(CIRCLE)}
OMITTED = "**Some findings were omitted to fit GitHub's size limit.** The counts and verdict cover the full report.\n\n"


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


def advice(item: Finding) -> str:
    if item.reason is not Reason.CODE:
        return ""
    result = item.assessment
    label = f"; {result.advice.value}"
    if result.skip:
        return f"{label} ({result.skip.value})"
    if result.summary:
        return f"{label}. Model summary: {literal(result.summary)}"
    return label


def describe(item: Finding) -> str:
    change = item.change
    if change.element:
        label = literal(f"{change.element} {change.name}")
        detail = f"{label} {literal(change.before)} → {literal(change.after)}"
    else:
        detail = "Only the picture changed"
    evidence = " " + literal(item.evidence) if item.evidence else ""
    command = f"\n\n  ```\n  {COMMAND}{change.key}\n  ```\n" if item.reason is Reason.UNEXPLAINED else ""
    return f"- {CIRCLE[item.verdict]} {detail}: **{item.reason.value}**{evidence}{advice(item)}{command}"


def capture_path(item: Finding) -> str:
    # The report reader supplies these names from its fixed capture list.
    return f"{item.change.screen}/{item.change.profile}"


def status(verdict: Verdict) -> str:
    return f"{CIRCLE[verdict]} {verdict.name.title()}"


def overview(captures: dict[str, list[Finding]]) -> str:
    columns = " | ".join(status(verdict) for verdict in CIRCLE)
    lines = [f"| Capture | {columns} |", "| --- | ---: | ---: | ---: |"]
    for path, items in captures.items():
        counts = Counter(item.verdict for item in items)
        cells = " | ".join(str(counts[verdict]) for verdict in CIRCLE)
        lines.append(f"| `{path}` | {cells} |")
    return "\n".join(lines) + "\n\n"


def artifacts(pr: Target) -> str:
    return (
        f"Download `visual-report` from the [RWX run]({RWX_URL}{pr.run_id}) while it's retained.\n\n"
        "<details>\n<summary>Download with the RWX CLI</summary>\n\n"
        f"`rwx artifacts download {pr.run_id} --task visual-report visual-report "
        "--auto-extract --output visual-report`\n\n"
        "</details>\n\n"
    )


def body(pr: Target, review: Review) -> str:
    text = f"## {status(review.verdict)} · Visual review\n\nHead `{pr.head}` · Advisory only\n\n"
    if review.note:
        return text + review.note.value + "\n"
    if not review.findings:
        return text + "No visual changes in the captured screens.\n"

    findings = sorted(review.findings, key=lambda item: PRIORITY[item.verdict])
    captures: dict[str, list[Finding]] = {}
    for item in findings:
        captures.setdefault(capture_path(item), []).append(item)

    text += f"**Visual changes:** {len(findings)} · **Changed captures:** {len(captures)}\n\n" + overview(captures)
    if any(item.reason is Reason.UNEXPLAINED for item in findings):
        text += (
            "To mark a change intended, post its `/visual intended` command alone in a PR comment "
            "(requires write access).\n\n"
        )
    return details(text + artifacts(pr) + "### Change details\n\n", captures, findings)


def capture_intro(path: str, verdict: Verdict) -> str:
    return (
        f"<details>\n<summary>{status(verdict)} · {path}</summary>\n\n"
        f"Screenshots: `before/{path}.png` · `after/{path}.png`\n\n"
    )


def details(text: str, captures: dict[str, list[Finding]], findings: list[Finding]) -> str:
    sections = {path: [capture_intro(path, items[0].verdict)] for path, items in captures.items()}
    close = "\n</details>\n\n"
    # Reserve the overview, warning and every accordion's framing before fitting complete findings.
    size = len((text + OMITTED).encode()) + sum(len((lines[0] + close).encode()) for lines in sections.values())
    warning = ""
    for item in findings:
        row = describe(item) + "\n"
        size += len(row.encode())
        if size > MAX_BODY:
            warning = OMITTED
            break
        sections[capture_path(item)].append(row)
    return text + warning + "".join("".join(lines) + close for lines in sections.values())

"""Read the linked GitHub issue and select only the evidence needed for one capture."""

import json
import re
from dataclasses import dataclass

from tools.ci.coverage.from_rwx import REPOSITORY
from tools.ci.visual_review import github
from tools.ci.visual_review.rules import Change, Skip

TEXT_BYTES = 4 * 1024
PATCH_BYTES = 12 * 1024
MAX_ITEMS = 16
WEB_SOURCE = re.compile(r"(?:apps/[\w-]+|host|shared)/web/(?:[\w-]+/)*[\w.-]+\.(?:css|tsx?)")


@dataclass(frozen=True)
class Context:
    description: str
    issue: str


@dataclass(frozen=True)
class Prompt:
    keys: tuple[str, ...]
    text: str
    before: bytes
    after: bytes


def excerpt(value: str) -> str:
    encoded = value.strip().encode()
    if not encoded:
        raise ValueError
    if len(encoded) > TEXT_BYTES:
        return encoded[: TEXT_BYTES - 3].decode(errors="ignore") + "..."
    return value.strip()


def context(pr: github.Target) -> Context | Skip:
    pull = github.linked(pr)
    links = pull["closingIssuesReferences"]
    if links["totalCount"] == 0:
        return Skip.NO_ISSUE
    if links["totalCount"] > 1:
        return Skip.MULTIPLE
    (node,) = links["nodes"]
    if node["repository"]["nameWithOwner"] != REPOSITORY:
        return Skip.CONTEXT
    issue = github.request(f"issues/{int(node['number'])}")
    return Context(excerpt(pull["body"]), excerpt(issue["title"] + "\n" + (issue["body"] or "")))


def patch_for(file: github.Document) -> str:
    """A PR can supply source hints. Never let one select backend or credential files."""
    patch = file.get("patch")
    if not isinstance(patch, str) or len(patch.encode()) > PATCH_BYTES:
        return ""
    if not WEB_SOURCE.fullmatch(file["filename"]):
        return ""
    return patch


def measurement(change: Change) -> dict[str, str]:
    return {
        "id": change.key,
        "element": change.element,
        "property": change.name,
        "before": change.before,
        "after": change.after,
    }


def prepare(task: Context, changes: tuple[Change, ...], patches: dict[str, str], images: dict[str, bytes]) -> Prompt:
    """Never send the archive, raw report, replies, or unrelated files."""
    first = changes[0]
    path = f"{first.screen}/{first.profile}.png"
    before, after = (images[f"{side}/{path}"] for side in ("before", "after"))
    if not all(image.startswith(b"\x89PNG\r\n\x1a\n") for image in (before, after)):
        raise ValueError
    paths = set().union(*(change.sources for change in changes)) & patches.keys()
    diff = {name: patches[name] for name in sorted(paths)}
    if not diff or not all(diff.values()) or len(json.dumps(diff, ensure_ascii=False).encode()) > PATCH_BYTES:
        raise ValueError
    data = {
        "description": task.description,
        "issue": task.issue,
        "screen": first.screen,
        "profile": first.profile,
        "changes": [measurement(change) for change in changes],
        "diff": diff,
    }
    return Prompt(tuple(change.key for change in changes), json.dumps(data, ensure_ascii=False), before, after)

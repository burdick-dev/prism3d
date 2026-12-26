"""Publish the verified prerelease on GitHub. Only the final workflow job may call this."""

from pathlib import Path
from typing import Any

from tools import process
from tools.release import history, notes, products
from tools.release.manifest import EvidenceError, sha256
from tools.release.plan import Plan


def owned(item: dict[str, Any], tag: str, body: str) -> bool:
    return bool(
        item["prerelease"]
        and item["name"] == f"Prism3D {tag}"
        and item["author"]["login"] == "github-actions[bot]"
        and (item["body"] or "").replace("\r\n", "\n") == body
    )


def find(tag: str, body: str) -> dict[str, Any] | None:
    matches = [item for item in history.releases(include_drafts=True) if item["tag_name"] == tag]
    if not matches:
        return None
    if len(matches) != 1 or not owned(matches[0], tag, body):
        raise EvidenceError(f"Unexpected release or draft for {tag}; inspect it before retrying")
    return matches[0]


def missing(item: dict[str, Any], expected: dict[str, str]) -> list[str]:
    for asset in item["assets"]:
        name = asset["name"]
        if asset["state"] != "uploaded" or name not in expected or asset["digest"] != expected[name]:
            raise EvidenceError(f"Refusing to replace or publish conflicting release asset: {name}")
    absent = sorted(expected.keys() - {asset["name"] for asset in item["assets"]})
    if not item["draft"] and (absent or not item["immutable"]):
        raise EvidenceError("Published release is incomplete or not immutable")
    return absent


FLAGS = ("--verify-tag", "--prerelease", "--latest=false")


def prepare(tag: str, body: str) -> dict[str, Any]:
    item = find(tag, body)
    if item is None:
        process.run(
            [
                "gh",
                "release",
                "create",
                tag,
                "--repo",
                products.REPOSITORY,
                *FLAGS,
                "--draft",
                "--title",
                f"Prism3D {tag}",
                "--notes",
                body,
            ]
        )
        item = find(tag, body)
    if item is None:
        raise EvidenceError(f"Cannot confirm draft creation for {tag}")
    return item


def complete(tag: str, body: str, release_id: int, expected: dict[str, str]) -> dict[str, Any]:
    item = find(tag, body)
    if not item or item["id"] != release_id or missing(item, expected):
        raise EvidenceError(f"Cannot confirm uploaded assets for {tag}")
    return item


def publish(approved: Plan, directory: Path, downloads: dict[str, str], record: dict[str, Any]) -> None:
    """Resume matching drafts, never overwrite an asset, and accept an exact completed retry."""
    tag = approved.review["tag"]
    body = notes.render(approved, record)
    expected = downloads.copy()
    for name in ("SHA256SUMS", "digests.json", "release.json"):
        expected[name] = sha256((directory / name).read_bytes())
    target = [tag, "--repo", products.REPOSITORY]
    item = prepare(tag, body)
    absent = missing(item, expected)
    if absent:
        process.run(["gh", "release", "upload", *target, *(directory / name for name in absent)])
        item = complete(tag, body, item["id"], expected)
    if item["draft"]:
        # gh release edit only applies --verify-tag when --tag is explicit.
        process.run(["gh", "release", "edit", *target, *FLAGS, "--tag", tag, "--notes", body, "--draft=false"])
        if complete(tag, body, item["id"], expected)["draft"]:
            raise EvidenceError(f"Cannot confirm publication for {tag}")

"""Read immutable GitHub releases with gh. Never publish or use a Git tag alone as a baseline."""

import json
from typing import Any

from tools import process
from tools.release import products
from tools.release.calver import alpha_key
from tools.release.manifest import LEGACY, Evidence, EvidenceError, document, matrix, sha256


def releases(*, include_drafts: bool = False) -> list[dict[str, Any]]:
    pages = json.loads(
        process.output(["gh", "api", "--paginate", "--slurp", f"repos/{products.REPOSITORY}/releases?per_page=100"])
    )
    return [item for page in pages for item in page if include_drafts or not item["draft"]]


def asset(version: str, name: str, digests: dict[str, str]) -> dict[str, Any]:
    command = ["gh", "release", "download", f"v{version}", "-R", products.REPOSITORY, "-p", name, "-O", "-"]
    data = process.output(command)
    if sha256(data.encode()) != digests.get(name):
        raise EvidenceError(f"GitHub digest mismatch for v{version}/{name}")
    return document(data)


def inventory(item: dict[str, Any]) -> dict[str, str]:
    if not (item.get("immutable") and item.get("prerelease") and item.get("published_at")):
        raise EvidenceError(f"Expected an immutable published prerelease: {item['tag_name']}")
    return {entry["name"]: entry["digest"] for entry in item["assets"] if entry["state"] == "uploaded"}


def source(version: str) -> str:
    return process.output(["git", "rev-parse", "--verify", f"refs/tags/v{version}^{{commit}}"]).strip()


def evidence(version: str, assets: dict[str, str]) -> Evidence:
    downloads = {name: value for name, value in assets.items() if name.endswith((".tgz", ".tar.gz"))}
    units = frozenset(
        unit for unit in products.ALL if set(products.archives(version, frozenset({unit}))) & downloads.keys()
    )
    build = Evidence(version, source(version), units, downloads, asset(version, "digests.json", assets))
    sums = "".join(f"{downloads[name][7:]}  {name}\n" for name in products.archives(version, units))
    if assets.get("SHA256SUMS") != sha256(sums.encode()):
        raise EvidenceError(f"Published checksum file differs from GitHub asset digests for v{version}")
    return build


def baseline(items: list[dict[str, Any]], channel: str) -> dict[str, Any]:
    """Reconstruct the last actual download per unit and compare with the published matrix."""
    if channel != "alpha":
        # Other channels are planning-only. Do not borrow an alpha installation as their history.
        for item in items:
            if (channel == "stable" and not item["prerelease"]) or f"-{channel}." in item["tag_name"]:
                raise EvidenceError(f"Review {channel} release history before enabling this channel")
        return {}

    candidates = {}
    for item in items:
        tag = item["tag_name"]
        version = tag.removeprefix("v")
        key = (0, 0, 0, 0) if version == LEGACY else alpha_key(version)
        if tag.startswith("v") and key is not None:
            candidates[key] = item
        elif "-alpha." in tag:
            raise EvidenceError(f"Unrecognized published alpha: {tag}")
    if not candidates:
        raise EvidenceError("Missing published alpha history; do not infer a baseline from Git tags")

    latest = candidates[max(candidates)]
    records: dict[str, dict[str, Any]] = {}
    for key in sorted(candidates, reverse=True):
        item = candidates[key]
        version = item["tag_name"][1:]
        assets = inventory(item)
        # At most one download of digests.json per unit, even after many skipped releases.
        missing = products.ALL - records.keys()
        if item is not latest and not (assets.keys() & set(products.archives(version, frozenset(missing)))):
            continue
        build = evidence(version, assets)
        if item is latest:
            current = build
            published = {} if version == LEGACY else asset(version, "release.json", assets)
        for unit in missing & build.units:
            records[unit] = build.record(unit, updated=item is latest)
        if records.keys() >= products.ALL:
            break
    if not records.keys() >= products.ALL:
        raise EvidenceError("Incomplete product history; review missing packages")
    day = published.get("verified_on", latest["published_at"][:10])
    expected = matrix(current, day, records)
    if current.version != LEGACY and (published != expected or day > latest["published_at"][:10]):
        raise EvidenceError("Release matrix does not match immutable package, digest and Git history")
    return {**expected, "published_at": latest["published_at"]}

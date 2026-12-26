"""Read immutable GitHub releases with gh. Never publish or use a Git tag alone as a baseline."""

import json
from datetime import date
from typing import Any

from tools import process
from tools.release import products
from tools.release.calver import channel_key
from tools.release.manifest import LEGACY, UNAVAILABLE, Evidence, EvidenceError, document, matrix, sha256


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
    # These two immutable alphas predate the organization rename. Verify the
    # original bytes first, then compare and carry forward the new locations.
    # Parse after translation so colliding inventory keys are still rejected.
    if version in (LEGACY, "2026.12.0-alpha.1"):
        previous = "burdick-dev"
        data = data.replace(f'"ghcr.io/{previous}/', f'"{products.REGISTRY}/')
        data = data.replace(f'"https://github.com/{previous}/prism3d/', f'"{products.SOURCE}/')
    return document(data)


def inventory(item: dict[str, Any], channel: str = "alpha") -> dict[str, str]:
    if not (item.get("immutable") and item.get("published_at") and item.get("prerelease") is (channel != "stable")):
        raise EvidenceError(f"Expected an immutable published {channel} release: {item['tag_name']}")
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


def published(items: list[dict[str, Any]], channel: str) -> list[dict[str, Any]]:
    candidates = {}
    for item in items:
        tag = item["tag_name"]
        version = tag.removeprefix("v")
        key = channel_key(version, channel)
        if channel == "alpha" and version == LEGACY:
            key = (0, 0, 0, 0)
        if tag.startswith("v") and key is not None:
            candidates[key] = item
        elif f"-{channel}." in tag:
            raise EvidenceError(f"Unrecognized published {channel}: {tag}")
    if not candidates:
        raise EvidenceError(f"Missing published {channel} history; do not infer a baseline from Git tags")
    return [candidates[key] for key in sorted(candidates, reverse=True)]


def carried(build: Evidence, assets: dict[str, str], unit: str, channel: str) -> dict[str, Any]:
    expected = build.record(unit, updated=False)
    if channel != "alpha" and unit in products.APPLICATIONS:
        # The current release cannot revise a carried product's upgrade guidance.
        prior = asset(build.version, "release.json", assets)
        expected["upgrade"] = prior["products"][unit]["upgrade"]
        if prior["channel"] != channel or prior["products"][unit] != {**expected, "status": "updated"}:
            raise EvidenceError(f"Invalid originating release for {unit}")
    return expected


def reconstruct(current: Evidence, older: list[dict[str, Any]], channel: str = "alpha") -> dict[str, dict[str, Any]]:
    """Fetch digests once per originating release, even after many skipped releases."""
    records = {unit: current.record(unit, updated=True) for unit in current.units}
    for item in older:
        missing = products.ALL - records.keys()
        if not missing:
            break
        version = item["tag_name"][1:]
        assets = inventory(item, channel)
        if assets.keys().isdisjoint(products.archives(version, frozenset(missing))):
            continue
        build = evidence(version, assets)
        for unit in missing & build.units:
            records[unit] = carried(build, assets, unit, channel)
    if not records.keys() >= products.ALL:
        raise EvidenceError("Incomplete product history; review missing packages")
    return records


def alpha_baseline(items: list[dict[str, Any]]) -> dict[str, Any]:
    """Reconstruct the last actual download per unit and compare with the published matrix."""
    latest, *older = published(items, "alpha")
    assets = inventory(latest)
    current = evidence(latest["tag_name"][1:], assets)
    records = reconstruct(current, older)
    record = {} if current.version == LEGACY else asset(current.version, "release.json", assets)
    day = record.get("verified_on", latest["published_at"][:10])
    expected = matrix(current, day, records)
    if current.version != LEGACY and (record != expected or day > latest["published_at"][:10]):
        raise EvidenceError("Release matrix does not match immutable package, digest and Git history")
    return {**expected, "published_at": latest["published_at"]}


def verified_identity(record: dict[str, Any], latest: dict[str, Any], channel: str, sha: str) -> None:
    identity = {"schema": 1, "channel": channel, "tag": latest["tag_name"], "sha": sha}
    if type(record.get("schema")) is not int or any(record.get(k) != value for k, value in identity.items()):
        raise EvidenceError("Release matrix does not identify the published source")
    try:
        day = date.fromisoformat(record["verified_on"])
        if day.isoformat() != record["verified_on"] or day > date.fromisoformat(latest["published_at"][:10]):
            raise EvidenceError("Inconsistent release dates")
    except (KeyError, TypeError, ValueError) as error:
        raise EvidenceError("Missing or invalid release dates") from error


def public_matrix(items: list[dict[str, Any]], channel: str) -> dict[str, Any]:
    """Read-only consumer. This never enables a new publishing channel in the planner."""
    if channel == "alpha":
        return alpha_baseline(items)
    if channel not in ("beta", "stable"):
        raise EvidenceError("No public release information for this channel")
    latest, *older = published(items, channel)
    assets = inventory(latest, channel)
    current = evidence(latest["tag_name"][1:], assets)
    record = asset(current.version, "release.json", assets)
    verified_identity(record, latest, channel, current.sha)
    records = reconstruct(current, older, channel)
    verify_products(record["products"], records)
    if record["support"] != {"postgres": records["postgres"]}:
        raise EvidenceError("Incorrect support chart")
    return {**record, "published_at": latest["published_at"]}


def verify_products(entries: dict[str, Any], records: dict[str, dict[str, Any]]) -> None:
    """Check the downloads and OCI inventory against each product's own immutable release."""
    if not isinstance(entries, dict) or entries.keys() != products.APPLICATIONS.union(UNAVAILABLE):
        raise EvidenceError("Incomplete installation matrix")
    for unit in UNAVAILABLE:
        if entries[unit] != {"status": "unavailable"}:
            raise EvidenceError(f"Unsupported standalone distribution: {unit}")
    for unit in products.APPLICATIONS:
        record = entries[unit]
        if not isinstance(record, dict) or not matches_product(record, records[unit]):
            raise EvidenceError(f"Incorrect installation references for {unit}")


def matches_product(record: dict[str, Any], expected: dict[str, Any]) -> bool:
    if expected["status"] == "unchanged":
        return record == expected
    # Don't infer the policy for an updated beta or stable product from the alpha defaults.
    return isinstance(record.get("upgrade"), dict) and record == {**expected, "upgrade": record["upgrade"]}


def baseline(items: list[dict[str, Any]], channel: str) -> dict[str, Any]:
    if channel == "alpha":
        return alpha_baseline(items)
    # Other channels are planning-only. Do not borrow an alpha installation as their history.
    for item in items:
        if (channel == "stable" and not item["prerelease"]) or f"-{channel}." in item["tag_name"]:
            raise EvidenceError(f"Review {channel} release history before enabling this channel")
    return {}

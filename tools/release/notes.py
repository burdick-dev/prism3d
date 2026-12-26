"""Curated changes for a reviewed plan and one announcement for its verified product matrix."""

from __future__ import annotations

import base64
import re
from typing import TYPE_CHECKING, Any

from tools.release import manifest, products
from tools.release.manifest import EvidenceError

if TYPE_CHECKING:
    from tools.release.plan import Plan

Changes = dict[str, list[str]]
APPLICATIONS = {"workshop": "Prism3D Workshop", "filament": "Filament by Prism3D (standalone)"}
WORKSHOP_INSTALL = "Install the Workshop as one unit. Do not mix in standalone versions of its apps."
UNKNOWN = "**Compatibility unknown.** Do not upgrade until the release owner confirms a supported path."

# Changes are prose, not Markdown. Only the renderer supplies links, versions and headings.
PUNCTUATION = " .,;:!?'\"\u2019“”()\u2013—%+°-"
REFERENCE = re.compile(
    r"\w\.[^\W\d_]|\d+\.\d+\.\d+|\b[0-9a-f]{7,40}\b|^\d+[.)] "
    r"|\b(?:https?|ftp|mailto|javascript):|^(?:feat|fix|chore|docs|refactor)(?:\([^)]*\))?!?:"
    r"|\b(?:alpha|beta|changelog|change log|merge pull request|what['\u2019]s changed)\b",
    re.IGNORECASE,
)


def valid_change(value: object) -> bool:
    if not isinstance(value, str) or not 1 <= len(value) <= 240:
        return False
    return (
        value[0].isalnum()
        and value == value.strip()
        and all(char.isalnum() or char in PUNCTUATION for char in value)
        and not REFERENCE.search(value)
    )


def require_changes(changes: Changes | None, units: frozenset[str]) -> Changes:
    expected = units & manifest.SHIPPING
    if not isinstance(changes, dict) or not expected or changes.keys() != expected:
        raise EvidenceError(f"Supply --notes for exactly these selected products: {sorted(expected)}")
    for unit, bullets in changes.items():
        if not isinstance(bullets, list) or not 1 <= len(bullets) <= 10:
            raise EvidenceError(f"Expected 1 to 10 reviewed changes for {unit}")
        if not all(valid_change(bullet) for bullet in bullets):
            raise EvidenceError(f"Expected short plain-text changes without links, versions or markup for {unit}")
    return changes


def guidance(policy: object) -> list[str]:
    """An empty list alone is not evidence for either a safe upgrade or a fresh install."""
    if manifest.encoded(policy) != manifest.encoded(manifest.ALPHA_UPGRADE):
        return [UNKNOWN]
    upgrade = manifest.ALPHA_UPGRADE
    return [
        "- Breaking changes: yes.",
        "- Supported starting versions: none. Do not upgrade in place.",
        f"- Migration: **{upgrade['migration']}**.",
        "- Backup required: back up your data and keys before changing versions.",
        f"- Manual steps: {upgrade['manual_steps']}",
        f"- Recovery: {upgrade['recovery']}",
    ]


def links(unit: str, entry: dict[str, Any]) -> str:
    """Carried products use their original downloads and guide, not the announcement's tag."""
    tag = f"v{entry['version']}"
    downloads = entry["downloads"]
    chart = products.CHARTS[unit]
    helm = downloads[products.chart_archive(chart, entry["version"])]["url"]
    if unit == "postgres":
        return f"[Helm chart]({helm})"
    compose = downloads[products.compose_archive(chart, entry["version"])]["url"]
    guide = f"{products.SOURCE}/blob/{tag}/deploy/alpha/README.md"
    return f"[Compose]({compose}) · [Helm]({helm}) · [Install and verify]({guide})"


def section(unit: str, title: str, entry: dict[str, Any], changes: Changes) -> str:
    version = entry["version"]
    url = f"{products.SOURCE}/releases/tag/v{version}"
    lines = [f"## {title} · [{version}]({url}) · {entry['status']}"]
    if entry["status"] == "unchanged":
        lines.append("No action needed for this release.")
    elif unit == "workshop":
        lines.append(WORKSHOP_INSTALL)
    if unit in changes:
        lines.append("\n".join(f"- {change}" for change in changes[unit]))
    lines.append(links(unit, entry))
    return "\n\n".join(lines)


def unavailable(record: dict[str, Any]) -> str:
    names = [unit.title() for unit, entry in record["products"].items() if entry["status"] == "unavailable"]
    return (
        "## Unavailable\n\n"
        f"No standalone packages for {' or '.join(sorted(names))}. "
        "Home Assistant Apps are not included in this release."
    )


def reviewed_changes(approved: Plan, record: dict[str, Any]) -> Changes:
    review = approved.review
    changes = require_changes(review["request"].get("notes"), approved.units)
    if record["channel"] != "alpha" or review["request"]["channel"] != "alpha":
        raise EvidenceError("Only alpha announcements are enabled")
    entries = manifest.entries(record)
    updated = {unit for unit, entry in entries.items() if entry["status"] == "updated"}
    if updated != approved.units or (record["tag"], record["sha"]) != (review["tag"], review["sha"]):
        raise EvidenceError("The verified announcement does not match the reviewed release")
    policy = review["upgrade"]
    if any(entries[unit].get("upgrade") != policy for unit in changes):
        raise EvidenceError("Upgrade guidance differs from the reviewed plan")
    return changes


def render(approved: Plan, record: dict[str, Any]) -> str:
    """Use only the changes in the approved tag and the matrix reproduced by public verification."""
    changes = reviewed_changes(approved, record)
    affected = " and ".join(title for unit, title in APPLICATIONS.items() if unit in changes)
    sections = [
        f"**Alpha prerelease for evaluation.** New packages for {affected}. Products can skip calendar versions.",
        f"See [release.json]({products.SOURCE}/releases/download/{record['tag']}/release.json) "
        "for the full package list and checksums. Use the verification files from each product's own release.",
        "## Before installing an updated product\n\n" + "\n".join(guidance(approved.review["upgrade"])),
        *(section(unit, title, record["products"][unit], changes) for unit, title in APPLICATIONS.items()),
        section("postgres", "Optional Postgres chart", record["support"]["postgres"], changes),
        unavailable(record),
    ]
    # One common GitHub request for every installation. The host verifies these
    # exact bytes against GitHub's release.json asset digest before comparing.
    inventory = base64.b64encode(manifest.encoded(record).encode()).decode("ascii")
    sections.append(f"<!-- prism3d-release-v1:{inventory} -->")
    return "\n\n".join(sections)

"""Build a product matrix from verified package evidence, not from the last Git tag."""

import hashlib
import json
import re
from dataclasses import dataclass
from datetime import date
from pathlib import Path
from typing import Any

from tools.process import ToolError
from tools.release import products

LEGACY = "0.1.0-alpha.1"
SHIPPING = products.APPLICATIONS
UNAVAILABLE = ("printers", "projects")

# These are reviewed with the plan. A future channel needs its own upgrade policy.
ALPHA_UPGRADE = {
    "supported_from": [],
    "breaking_changes": True,
    "migration": "fresh install only",
    "backup_required": True,
    "manual_steps": "Preserve data and keys. Install into new databases; do not migrate an older alpha in place.",
    "recovery": "Keep the old installation and restore its matching backup with its original version.",
}


class EvidenceError(ToolError):
    """Publication cannot continue with missing, ambiguous or inconsistent evidence."""


def sha256(data: bytes) -> str:
    return "sha256:" + hashlib.sha256(data).hexdigest()


def encoded(value: object) -> str:
    return json.dumps(value, sort_keys=True, indent=2, allow_nan=False) + "\n"


def document(data: str) -> dict[str, Any]:
    """Reject ambiguous keys at every release input boundary, including tag review."""

    def unique(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
        result = dict(pairs)
        if len(result) != len(pairs):
            raise EvidenceError("Duplicate key in release JSON")
        return result

    try:
        value = json.loads(data, object_pairs_hook=unique)
    except ValueError as error:
        raise EvidenceError("Expected valid release JSON") from error
    if not isinstance(value, dict):
        raise EvidenceError("Expected a release object")
    return value


def require_inventory(values: dict[str, str], expected: list[str]) -> None:
    if set(values) != set(expected):
        raise EvidenceError(f"Unexpected or missing artifacts: {sorted(set(values) ^ set(expected))}")
    for name, digest in values.items():
        if not isinstance(digest, str) or not re.fullmatch(r"sha256:[0-9a-f]{64}", digest):
            raise EvidenceError(f"Invalid digest for {name}")


@dataclass(frozen=True)
class Evidence:
    """Only artifacts added by this release. Carried entries keep their original source."""

    version: str
    sha: str
    units: frozenset[str]
    downloads: dict[str, str]
    oci: dict[str, str]

    def __post_init__(self) -> None:
        if not products.valid_selection(self.units) or not re.fullmatch("[0-9a-f]{40}", self.sha):
            raise EvidenceError("Invalid release scope or source revision")
        require_inventory(self.downloads, products.archives(self.version, self.units))
        require_inventory(self.oci, products.references(self.version, self.units))

    def record(self, unit: str, *, updated: bool) -> dict[str, Any]:
        if unit not in self.units:
            raise EvidenceError(f"No published evidence for {unit}")
        scope = frozenset({unit})
        url = f"{products.SOURCE}/releases/download/v{self.version}"
        record: dict[str, Any] = {
            "status": "updated" if updated else "unchanged",
            "version": self.version,
            "sha": self.sha,
            "oci": {key: self.oci[key] for key in products.references(self.version, scope)},
            "downloads": {
                name: {"url": f"{url}/{name}", "digest": self.downloads[name]}
                for name in products.archives(self.version, scope)
            },
        }
        if unit in SHIPPING:
            record["distributions"] = ["compose", "helm"]
            if self.version != LEGACY:
                record["upgrade"] = ALPHA_UPGRADE
        return record


def matrix(latest: Evidence, day: str, records: dict[str, dict[str, Any]]) -> dict[str, Any]:
    """Keep optional infrastructure distinct from independently installable products."""
    try:
        date.fromisoformat(day)
    except (TypeError, ValueError) as error:
        raise EvidenceError("Missing UTC release date") from error
    return {
        "schema": 1,
        "tag": f"v{latest.version}",
        "channel": "alpha",
        "sha": latest.sha,
        "verified_on": day,
        "products": {
            **{name: records[name] for name in SHIPPING},
            **{name: {"status": "unavailable"} for name in UNAVAILABLE},
        },
        "support": {"postgres": records["postgres"]},
    }


def entries(previous: dict[str, Any]) -> dict[str, Any]:
    if not previous:
        return {}
    return {**previous["products"], **previous["support"]}


def staged_downloads(version: str, units: frozenset[str], directory: Path) -> dict[str, str]:
    """Require the exact download inventory and its checksums, including on a retry."""
    downloads = {
        path.name: sha256(path.read_bytes()) for path in directory.iterdir() if path.name.endswith((".tgz", ".tar.gz"))
    }
    require_inventory(downloads, products.archives(version, units))
    expected = {f"{digest[7:]}  {name}" for name, digest in downloads.items()}
    lines = (directory / "SHA256SUMS").read_text().splitlines()
    if len(lines) != len(expected) or set(lines) != expected:
        raise EvidenceError("Download checksums differ from staged packages")
    return downloads


def release(evidence: Evidence, day: str, previous: dict[str, Any]) -> dict[str, Any]:
    records = entries(previous)
    for unit in products.ALL:
        if unit in evidence.units:
            records[unit] = evidence.record(unit, updated=True)
        elif unit not in records or records[unit].get("version") in (None, LEGACY):
            raise EvidenceError(f"Cannot carry forward {unit} without a verified calendar release")
        else:
            records[unit] = {**records[unit], "status": "unchanged"}
    return matrix(evidence, day, records)

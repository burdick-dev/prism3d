"""Opt-in, one-shot release comparison for operators. --github reads only public release metadata."""

import argparse
import sys
from dataclasses import asdict, dataclass
from typing import Any

from tools import process
from tools.release import history, products
from tools.release.calver import channel_key
from tools.release.manifest import LEGACY, EvidenceError, encoded


@dataclass(frozen=True)
class Notice:
    product: str
    installed: str
    available: str
    notes: str
    upgrade: dict[str, Any]


def key(version: str, channel: str) -> tuple[int, int, int, int]:
    if channel == "alpha" and version == LEGACY:
        return (0, 0, 0, 0)
    result = channel_key(version, channel)
    if result is None:
        raise EvidenceError(f"Expected a valid {channel} product version")
    return result


def requirements(policy: dict[str, Any]) -> dict[str, Any]:
    for name in ("manual_steps", "migration", "recovery"):
        if not isinstance(policy.get(name), str) or not policy[name].strip():
            raise EvidenceError("Incomplete upgrade guidance")
    for name in ("breaking_changes", "backup_required"):
        if not isinstance(policy.get(name), bool):
            raise EvidenceError("Missing breaking-change or backup declaration")
    sources = policy.get("supported_from")
    if not isinstance(sources, list) or not all(valid_source(source) for source in sources):
        raise EvidenceError("Expected explicit supported starting versions")
    return policy


def valid_source(source: object) -> bool:
    return isinstance(source, str) and bool(source.strip())


def compare(matrix: dict[str, Any], product: str, installed: str, channel: str) -> Notice | None:
    """Use the product version, never the website build or the newest repository tag."""
    if product not in products.APPLICATIONS or matrix["channel"] != channel:
        return None
    entry = matrix["products"][product]
    if entry["status"] == "unavailable":
        return None
    version = entry["version"]
    if key(version, channel) <= key(installed, channel):
        return None
    # A user who skipped the original update still needs its notes, not the
    # unrelated release which most recently carried this product forward.
    notes = f"{products.SOURCE}/releases/tag/v{version}"
    return Notice(product, installed, version, notes, requirements(entry["upgrade"]))


def check(product: str, installed: str, channel: str) -> Notice | None:
    key(installed, channel)
    try:
        matrix = history.public_matrix(history.releases(), channel)
        return compare(matrix, product, installed, channel)
    except (OSError, KeyError, ValueError, AttributeError, TypeError, process.ToolError) as error:
        raise EvidenceError(
            "Cannot verify the release history. Check connectivity and local tags, then retry."
        ) from error


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--github", action="store_true", required=True, help="read GitHub releases once with gh")
    parser.add_argument("--product", required=True, choices=sorted(products.APPLICATIONS))
    parser.add_argument("--channel", required=True, choices=("alpha", "beta", "stable"))
    parser.add_argument("--installed", required=True, help="Installed product version without the v prefix")
    args = parser.parse_args(argv)

    def run() -> None:
        notice = check(args.product, args.installed, args.channel)
        print(encoded({"update": asdict(notice) if notice else None}), end="")

    return process.exit_status(run)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

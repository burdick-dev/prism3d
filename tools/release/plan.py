"""Read Git and, with --github, published GitHub history. Never write a tag, release or package."""

from __future__ import annotations

import argparse
import sys
from collections.abc import Callable, Mapping, Sequence
from dataclasses import asdict, dataclass
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from tools import process
from tools.ci.browser_apps import published_uses
from tools.process import ToolError
from tools.release import calver, history, impact, notes, products
from tools.release.manifest import (
    ALPHA_UPGRADE,
    LEGACY,
    SHIPPING,
    UNAVAILABLE,
    EvidenceError,
    document,
    encoded,
    entries,
    sha256,
)


@dataclass(frozen=True)
class Request:
    month: str
    channel: str
    revision: int | None
    include: list[str]
    exclude: dict[str, str]
    review_unknown: str
    notes: notes.Changes | None = None

    def __post_init__(self) -> None:
        calver.validate(self.month, self.channel, self.revision)
        if (
            not isinstance(self.include, list)
            or any(not isinstance(name, str) for name in self.include)
            or not isinstance(self.exclude, dict)
            or not isinstance(self.review_unknown, str)
        ):
            raise EvidenceError("Invalid release options")
        self.check_overrides()

    def check_overrides(self) -> None:
        if (
            any(not isinstance(reason, str) or not reason.strip() for reason in self.exclude.values())
            or not (set(self.include) | self.exclude.keys()) <= SHIPPING
            or set(self.include) & self.exclude.keys()
        ):
            raise EvidenceError("Invalid release request; exclusions require a reason and cannot also be included")


@dataclass(frozen=True)
class Plan:
    review: dict[str, Any]
    previous: dict[str, Any]

    @property
    def units(self) -> frozenset[str]:
        return frozenset(self.review["selected"])


def changed(base: str, sha: str) -> list[str]:
    """A rename is both a removal from the old owner and an addition to the new owner."""
    result = process.run(["git", "merge-base", "--is-ancestor", base, sha], capture=True, check=False)
    if result.returncode:
        raise EvidenceError(f"Missing or divergent product history: {base} is not an ancestor of {sha}")
    paths = process.output(["git", "diff", "--no-renames", "--name-only", "-z", base, sha, "--"])
    return paths.rstrip("\0").split("\0") if paths else []


def select(
    previous: dict[str, Any],
    sha: str,
    consumers: Mapping[str, set[str]],
    diff: Callable[[str, str], list[str]],
) -> tuple[dict[str, list[str]], list[str]]:
    """Reuse each distinct comparison, but apply it only to units with that published baseline."""
    reasons: dict[str, list[str]] = {unit: [] for unit in products.ALL}
    unknown: set[str] = set()
    bases: dict[str, set[str]] = {}
    prior = entries(previous)
    for unit in products.ALL:
        if unit not in prior:
            reasons[unit].append("first publication on this channel")
        elif prior[unit]["version"] == LEGACY:
            reasons[unit].append("first verified calendar release")
        else:
            bases.setdefault(prior[unit]["sha"], set()).add(unit)
    for base, units in sorted(bases.items()):
        for path in diff(base, sha):
            affected = impact.classify(path, consumers)
            if affected is None:
                unknown.add(path)
                continue
            for unit in units & affected:
                reasons[unit].append(path)
    return reasons, sorted(unknown)


def apply_review(request: Request, reasons: dict[str, list[str]], unknown: list[str]) -> frozenset[str]:
    for unit in request.include:
        reasons[unit].append("explicit inclusion")
    if unknown:
        for unit in products.ALL:
            reasons[unit].append("unclassified inputs require review")
    if reasons["postgres"] and request.exclude:
        raise EvidenceError("Cannot exclude a consumer from the initial or shared chart release")
    return frozenset(unit for unit in products.ALL if reasons[unit] and unit not in request.exclude)


def generate(
    request: Request,
    sha: str,
    tags: list[str],
    previous: dict[str, Any],
    consumers: Mapping[str, set[str]],
    diff: Callable[[str, str], list[str]] = changed,
) -> Plan:
    version = calver.propose(tags, request.month, request.channel, request.revision)
    reasons, unknown = select(previous, sha, consumers, diff)
    selected = apply_review(request, reasons, unknown)
    if request.notes is not None:
        notes.require_changes(request.notes, selected)
    prior = entries(previous)
    review = {
        "request": asdict(request),
        "sha": sha,
        "tag": f"v{version}",
        "baseline": sha256(encoded(previous).encode()),
        "from": {
            unit: {"version": item["version"], "sha": item["sha"]} for unit, item in prior.items() if "sha" in item
        },
        "reasons": reasons,
        "unclassified": unknown,
        "selected": sorted(selected),
        "unavailable": list(UNAVAILABLE),
        "downloads": products.archives(version, selected),
        "oci": products.references(version, selected),
        "upgrade": ALPHA_UPGRADE if request.channel == "alpha" else None,
    }
    return Plan(review, previous)


def candidate(request: Request, sha: str, *, pushed: str | None = None, announcing: bool = False) -> Plan:
    tags = process.output(["git", "tag", "--list", "v*"]).splitlines()
    if pushed and pushed not in tags:
        raise EvidenceError("The pushed tag is missing from this checkout")
    if pushed:
        tags.remove(pushed)
    releases = history.releases()
    if announcing:
        # A lost response can leave the exact release public. Reconstruct its original
        # baseline here; the announcement must then verify every published byte.
        releases = [item for item in releases if item["tag_name"] != pushed]
    previous = history.baseline(releases, request.channel)
    if previous:
        process.run(["git", "merge-base", "--is-ancestor", previous["sha"], sha], capture=True)
    return generate(request, sha, tags, previous, published_uses(process.ROOT))


def read_notes(path: Path) -> notes.Changes:
    try:
        return document(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, EvidenceError) as error:
        raise EvidenceError(f"Cannot read --notes {path}: {error}") from error


def annotation(tag: str) -> dict[str, Any]:
    """An authorized tag creator approves the exact dry-run JSON as the annotated tag message."""
    message = process.output(["git", "for-each-ref", "--format=%(contents)", f"refs/tags/{tag}"])
    return document(message.partition("\n-----BEGIN ")[0])


def approved(version: str, sha: str, *, announcing: bool = False) -> Plan:
    """Recompute before each mutation, including a delayed retry on a fresh runner."""
    tag = f"v{version}"
    review = annotation(tag)
    try:
        request = Request(**review["request"])
    except (TypeError, KeyError) as error:
        raise EvidenceError("Expected a reviewed release plan in the tag annotation") from error
    if request.channel != "alpha":
        raise EvidenceError("Only alpha publication is enabled")
    result = candidate(request, sha, pushed=tag, announcing=announcing)
    if encoded(review) != encoded(result.review) or result.review["tag"] != tag:
        raise EvidenceError("Stale plan: review the commit, version, inputs and published baseline again")
    if not result.units or (review["unclassified"] and not request.review_unknown.strip()):
        raise EvidenceError("Cannot publish a no-op or unreviewed inputs")
    notes.require_changes(request.notes, result.units)
    return result


def public_changes(plan: Plan) -> list[str]:
    changes = plan.review["request"]["notes"]
    lines = []
    if changes is None:
        lines.append("Preview only; supply --notes for all selected products before tagging.")
    else:
        for unit in sorted(changes):
            lines.append(f"Public changes for {unit}:")
            lines.extend(f"  - {change}" for change in changes[unit])
    return [*lines, *notes.guidance(plan.review["upgrade"])]


def summary(plan: Plan) -> str:
    data = plan.review
    lines = [f"{data['tag']} at {data['sha']}", f"Baseline: {data['baseline']}"]
    for unit, reasons in sorted(data["reasons"].items()):
        before = data["from"].get(unit)
        source = f"{before['version']} at {before['sha']}" if before else "no prior release"
        state = "publish" if unit in plan.units else "keep"
        lines.append(f"{unit}: {state} (from {source})")
        lines.extend(f"  {reason}" for reason in reasons)
        if unit in data["request"]["exclude"]:
            lines.append(f"  excluded: {data['request']['exclude'][unit]}")
    lines.extend(f"  review: {path}" for path in data["unclassified"])
    lines.extend([*data["downloads"], *data["oci"]])
    if not plan.units:
        lines.append("No application release; do not tag.")
    else:
        lines.extend(public_changes(plan))
    if data["request"]["channel"] != "alpha":
        lines.append("Planning only; publication is disabled for this channel.")
    return "\n".join(lines)


def main(argv: Sequence[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--github", action="store_true", required=True, help="read immutable release evidence with gh")
    now = datetime.now(UTC)
    parser.add_argument("--month", default=f"{now.year}.{now.month}")
    parser.add_argument("--channel", choices=calver.CHANNELS, default="alpha")
    parser.add_argument("--revision", type=int)
    parser.add_argument("--include", action="append", default=[], choices=sorted(SHIPPING))
    parser.add_argument("--exclude", action="append", default=[], metavar="PRODUCT=REASON")
    parser.add_argument("--review-unknown", default="", metavar="REASON")
    parser.add_argument("--notes", type=Path, metavar="FILE", help="reviewed JSON changes by selected product")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args(argv)

    def run() -> None:
        exclusions = {}
        for spec in args.exclude:
            unit, _, reason = spec.partition("=")
            exclusions[unit] = reason
        changes = read_notes(args.notes) if args.notes else None
        request = Request(
            args.month, args.channel, args.revision, args.include, exclusions, args.review_unknown, changes
        )
        if process.output(["git", "status", "--porcelain"]):
            raise ToolError("Check out a clean reviewed commit before planning")
        sha = process.output(["git", "rev-parse", "HEAD"]).strip()
        ancestry = ["git", "merge-base", "--is-ancestor", sha, "origin/main"]
        if process.run(ancestry, capture=True, check=False).returncode:
            raise ToolError("Release source must be a reviewed commit on origin/main")
        result = candidate(request, sha)
        print(encoded(result.review).rstrip() if args.json else summary(result))
        if result.review["unclassified"] and not request.review_unknown.strip():
            raise EvidenceError("Review unclassified inputs before tagging; supply --review-unknown with a reason")

    return process.exit_status(run)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

"""Read bounded regular files from an RWX tar without extracting PR paths."""

import hashlib
import json
import tarfile
from dataclasses import asdict, dataclass
from itertools import product
from pathlib import Path
from typing import Any

from tools.ci.visual_review.rules import Change
from tools.e2e.visual import SCREENS
from tools.e2e.visual_report import Element, differences, read_element

CAPTURES = tuple(product(SCREENS, ("desktop-light", "phone-dark")))
SIDES = ("before", "after")
MAX_ARCHIVE = 16 * 1024 * 1024
MAX_JSON = 3 * 1024 * 1024  # A report that reaches MAX_CHANGES, each naming several source paths.
MAX_CHANGES = 3200  # 63 mapped targets x 2 profiles x 21 measurements today, with some headroom.


def member(bundle: tarfile.TarFile, entry: tarfile.TarInfo) -> bytes:
    limit = MAX_JSON if entry.name.endswith(".json") else MAX_ARCHIVE
    if not entry.isreg() or not 0 < entry.size <= limit or entry.issparse():
        raise ValueError
    source = bundle.extractfile(entry)
    if source is None:
        raise ValueError
    with source:
        return source.read()


def archive(path: Path) -> dict[str, bytes]:
    expected = {f"{side}/{s}/{p}.{ext}" for s, p in CAPTURES for side, ext in product(SIDES, ("png", "json"))}
    expected.add("report.json")
    files = {}
    with tarfile.open(path, "r:") as bundle:
        for entry in bundle:
            if entry.isdir():
                continue
            name = entry.name.removeprefix("./")
            expected.remove(name)  # Reject unexpected files and duplicates.
            files[name] = member(bundle, entry)
    if expected:
        raise ValueError
    return files


def elements(data: bytes) -> dict[str, Element]:
    record = json.loads(data)
    if not record or len(record) > 16:
        raise ValueError
    entries = {name: read_element(entry, name, Path("capture.json")) for name, entry in record.items()}
    for name, element in entries.items():
        validate(name, element)
    return entries


def validate(name: str, element: Element) -> None:
    properties = element.properties or {}
    if not name or len(properties) > 32 or len(element.sources) > 16:
        raise ValueError
    fields = [name, *properties, *properties.values(), *element.sources]
    if any(len(field) > 512 for field in fields):
        raise ValueError


def capture(files: dict[str, bytes], screen: str, profile: str) -> tuple[dict[str, object], list[Change]]:
    paths = [f"{side}/{screen}/{profile}" for side in SIDES]
    left, right = (elements(files[f"{path}.json"]) for path in paths)
    before, after = (files[f"{path}.png"] for path in paths)
    measured = differences(left, right)
    changes = [
        Change(screen, profile, d.element, d.property, d.before, d.after, frozenset(d.sources)) for d in measured
    ]
    if before != after and not measured:
        sources = frozenset(path for element in left.values() for path in element.sources)
        hashes = [hashlib.sha256(image).hexdigest() for image in (before, after)]
        changes.append(Change(screen, profile, "", "image", hashes[0], hashes[1], sources))
    return {
        "screen": screen,
        "profile": profile,
        "before": f"{paths[0]}.png",
        "after": f"{paths[1]}.png",
        "imageChanged": before != after,
        "properties": [asdict(d) for d in measured],
    }, changes


@dataclass(frozen=True)
class Report:
    changes: list[Change]
    images: dict[str, bytes]


def read_report(path: Path, base: str) -> Report:
    """Cross-check even an empty report against every pair. Never trust descriptions."""
    if path.stat().st_size > MAX_ARCHIVE:
        raise ValueError
    files = archive(path)
    report = json.loads(files["report.json"])
    changes = verified(files, report, base)
    return Report(changes, {name: data for name, data in files.items() if name.endswith(".png")})


def verified(files: dict[str, bytes], report: dict[str, Any], base: str) -> list[Change]:
    for item in report["changes"]:
        for measurement in item["properties"]:
            measurement.pop("description", None)
    pairs = [capture(files, *key) for key in CAPTURES]
    expected = {"version": 1, "base": base, "changes": [item for item, changes in pairs if changes]}
    changes = [change for _, group in pairs for change in group]
    if len(changes) > MAX_CHANGES or json.dumps(report, sort_keys=True) != json.dumps(expected, sort_keys=True):
        raise ValueError
    return changes

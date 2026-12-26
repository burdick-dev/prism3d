"""Read bounded regular files from an RWX tar without extracting PR paths."""

import hashlib
import json
import tarfile
from itertools import product
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.ci.visual_review.rules import Change
from tools.e2e.visual import SCREENS
from tools.e2e.visual_report import read_elements, write_report

CAPTURES = tuple(product(SCREENS.values(), ("desktop-light", "phone-dark")))
SIDES = ("before", "after")
MAX_ARCHIVE = 16 * 1024 * 1024
MAX_JSON = 512 * 1024
MAX_CHANGES = 400  # 16 mapped targets x 21 measurements today, with some headroom.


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
    if path.stat().st_size > MAX_ARCHIVE:
        raise ValueError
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


def validate(path: Path) -> None:
    entries = read_elements(path)
    if len(entries) > 16:
        raise ValueError
    for name, element in entries.items():
        properties = element.properties or {}
        if not name or len(properties) > 32 or len(element.sources) > 16:
            raise ValueError
        fields = [name, *properties, *properties.values(), *element.sources]
        if any(len(field) > 512 for field in fields):
            raise ValueError


def image_change(root: Path, screen: str, profile: str) -> Change:
    elements = read_elements(root / f"before/{screen}/{profile}.json")
    sources = frozenset(path for element in elements.values() for path in element.sources)
    hashes = [hashlib.sha256((root / f"{side}/{screen}/{profile}.png").read_bytes()).hexdigest() for side in SIDES]
    return Change(screen, profile, "", "image", hashes[0], hashes[1], sources)


def verified(root: Path, base: str) -> list[Change]:
    report = json.loads((root / "report.json").read_bytes())
    write_report(root, root / "expected", base, SCREENS.values())
    expected = json.loads((root / "expected/report.json").read_bytes())
    if json.dumps(report, sort_keys=True) != json.dumps(expected, sort_keys=True):
        raise ValueError
    changes = []
    for item in expected["changes"]:
        screen, profile = item["screen"], item["profile"]
        if not item["properties"]:
            changes.append(image_change(root, screen, profile))
        for row in item["properties"]:
            changes.append(
                Change(
                    screen,
                    profile,
                    row["element"],
                    row["property"],
                    row["before"],
                    row["after"],
                    frozenset(row["sources"]),
                )
            )
    return changes


def read_report(path: Path, base: str) -> list[Change]:
    """Cross-check even an empty report against all four pairs. Never trust descriptions."""
    with TemporaryDirectory() as directory:
        root = Path(directory)
        for name, data in archive(path).items():
            file = root / name
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_bytes(data)
            if file.suffix == ".json" and name != "report.json":
                validate(file)
        changes = verified(root, base)
        if len(changes) > MAX_CHANGES:
            raise ValueError
        return changes

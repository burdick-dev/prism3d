"""Compare captures from one Chromium installation and package the review evidence."""

import json
from collections.abc import Iterable
from dataclasses import asdict, dataclass
from pathlib import Path

from tools.process import ToolError


@dataclass(frozen=True)
class Element:
    sources: list[str]
    properties: dict[str, str] | None


@dataclass(frozen=True)
class Difference:
    element: str
    property: str
    before: str
    after: str
    sources: list[str]


def read_elements(file: Path) -> dict[str, Element]:
    record = json.loads(file.read_text())
    if not isinstance(record, dict) or not record:
        raise ToolError(f"Empty structural record: {file}")
    result = {}
    for name, entry in record.items():
        element = Element(**entry)
        properties = element.properties
        if properties is not None and (
            not isinstance(properties, dict)
            or not properties
            or not all(isinstance(v, str) for v in properties.values())
        ):
            raise ToolError(f"Invalid properties for {name} in {file}")
        if not isinstance(element.sources, list) or not all(isinstance(s, str) for s in element.sources):
            raise ToolError(f"Invalid sources for {name} in {file}")
        result[name] = element
    return result


def differences(before: dict[str, Element], after: dict[str, Element]) -> list[Difference]:
    if before.keys() != after.keys():
        raise ToolError("The two renders used different element mappings")
    result = []
    for name, element in before.items():
        left, right = element.properties, after[name].properties
        if left is None or right is None:
            if left != right:
                result.append(
                    Difference(name, "present", str(left is not None), str(right is not None), element.sources)
                )
            continue
        if left.keys() != right.keys():
            raise ToolError(f"The two renders measured different properties for {name}")
        for key, value in left.items():
            if value != right[key]:
                result.append(Difference(name, key, value, right[key], element.sources))
    return result


def compare_screen(work: Path, report: Path, screen: str, profile: str) -> dict[str, object] | None:
    images = [Path(side, screen, f"{profile}.png") for side in ("before", "after")]
    records = [path.with_suffix(".json") for path in images]
    before, after = (read_elements(work / record) for record in records)
    changes = differences(before, after)
    # Both lossless PNGs come from the same Chromium encoder, with no timestamps or metadata added.
    first, second = ((work / image).read_bytes() for image in images)
    if not first or not second:
        raise ToolError(f"Empty screenshot for {screen}/{profile}")
    for path in [*records, *images]:
        (report / path).parent.mkdir(parents=True, exist_ok=True)
        (report / path).write_bytes((work / path).read_bytes())
    if first == second and not changes:
        return None
    return {
        "screen": screen,
        "profile": profile,
        "before": images[0].as_posix(),
        "after": images[1].as_posix(),
        "imageChanged": first != second,
        "properties": [
            asdict(d) | {"description": f"{d.element} {d.property} {d.before} → {d.after}"} for d in changes
        ],
    }


def write_report(work: Path, report: Path, base: str, screens: Iterable[str]) -> None:
    try:
        changes = [
            change
            for screen in screens
            for profile in ("desktop-light", "phone-dark")
            if (change := compare_screen(work, report, screen, profile))
        ]
        result = {"version": 1, "base": base, "changes": changes}
        (report / "report.json").write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n")
    except (OSError, ValueError, TypeError) as error:
        raise ToolError(f"Could not package visual captures in {work}: {error}") from error

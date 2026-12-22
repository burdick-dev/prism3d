"""Re-encode perf's folded CPU stacks without changing sample counts or source positions."""

import re
from collections.abc import Iterable
from typing import Any

COUNT = re.compile(r"[1-9][0-9]*")
LOCATION = re.compile(r"(.*?) \((.+):([0-9]+)\)")


class FoldedProfileError(Exception):
    """A folded profile that is empty or has a line that is not a stack and a positive count."""

    def __init__(self, line_number: int | None) -> None:
        where = "the folded CPU profile contains no stacks" if line_number is None else f"line {line_number}"
        super().__init__(f"{where}: expected a stack and a positive sample count")
        self.line_number = line_number


def folded_stack(line: str, number: int) -> tuple[list[str], int]:
    """Split one folded line into its root-to-leaf frames and its sample count."""
    fields = line.rsplit(maxsplit=1)
    if len(fields) != 2 or COUNT.fullmatch(fields[1]) is None:
        raise FoldedProfileError(number)
    return fields[0].split(";"), int(fields[1])


def frame(text: str) -> dict[str, Any]:
    """Describe a frame, separating the source position perf appended to its name."""
    location = LOCATION.fullmatch(text)
    if location is None:
        return {"name": text}
    name, path, line_number = location.groups()
    return {"name": name, "file": path, "line": int(line_number)}


def speedscope(lines: Iterable[str], name: str) -> dict[str, Any]:
    """Build a Speedscope sampled profile from folded stacks, sharing each distinct frame."""
    frames: list[dict[str, Any]] = []
    indexes: dict[str, int] = {}
    samples: list[list[int]] = []
    weights: list[int] = []
    for number, line in enumerate(lines, 1):
        if not line.strip():
            continue
        stack, count = folded_stack(line, number)
        for text in stack:
            if text not in indexes:
                indexes[text] = len(frames)
                frames.append(frame(text))
        samples.append([indexes[text] for text in stack])
        weights.append(count)
    if not samples:
        raise FoldedProfileError(None)
    profile = {
        "type": "sampled",
        "name": name,
        "unit": "none",
        "startValue": 0,
        "endValue": sum(weights),
        "samples": samples,
        "weights": weights,
    }
    return {
        "$schema": "https://www.speedscope.app/file-format-schema.json",
        "shared": {"frames": frames},
        "profiles": [profile],
    }

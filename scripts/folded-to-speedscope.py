"""Re-encode perf's folded CPU stacks without changing sample counts or source positions."""

import json
import re
import sys


def folded_stack(line, number):
    fields = line.rsplit(maxsplit=1)
    if len(fields) != 2 or re.fullmatch(r"[1-9][0-9]*", fields[1]) is None:
        raise ValueError(f"line {number}: expected a stack and a positive sample count")
    stack, count = fields
    return stack.split(";"), int(count)


def frame_index(text, frames, frame_ids):
    if text in frame_ids:
        return frame_ids[text]
    index = len(frames)
    frame_ids[text] = index
    location = re.fullmatch(r"(.*?) \((.+):([0-9]+)\)", text)
    if location:
        name, path, line_number = location.groups()
        frames.append({"name": name, "file": path, "line": int(line_number)})
    else:
        frames.append({"name": text})
    return index


def speedscope(lines):
    frames = []
    frame_ids = {}
    samples = []
    weights = []
    for number, line in enumerate(lines, 1):
        if not line.strip():
            continue
        stack, count = folded_stack(line, number)
        samples.append([frame_index(text, frames, frame_ids) for text in stack])
        weights.append(count)
    if not samples:
        raise ValueError("the folded CPU profile contains no stacks")
    return {
        "$schema": "https://www.speedscope.app/file-format-schema.json",
        "shared": {"frames": frames},
        "profiles": [
            {
                "type": "sampled",
                "name": "filament-service check-catalog",
                "unit": "none",
                "startValue": 0,
                "endValue": sum(weights),
                "samples": samples,
                "weights": weights,
            }
        ],
    }


if __name__ == "__main__":
    try:
        json.dump(speedscope(sys.stdin), sys.stdout, separators=(",", ":"))
    except ValueError as error:
        sys.exit(str(error))

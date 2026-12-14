"""Re-encode perf's folded CPU stacks without changing sample counts or source positions."""

import json
import re
import sys


def speedscope(lines):
    frames = []
    frame_ids = {}
    samples = []
    weights = []
    for number, line in enumerate(lines, 1):
        if not line.strip():
            continue
        fields = line.rsplit(maxsplit=1)
        if len(fields) != 2 or re.fullmatch(r"[1-9][0-9]*", fields[1]) is None:
            raise ValueError(f"line {number}: expected a stack and a positive sample count")
        stack, count = fields
        sample = []
        for text in stack.split(";"):
            if text not in frame_ids:
                frame_ids[text] = len(frames)
                location = re.fullmatch(r"(.*?) \((.+):([0-9]+)\)", text)
                if location:
                    name, path, line_number = location.groups()
                    frames.append({"name": name, "file": path, "line": int(line_number)})
                else:
                    frames.append({"name": text})
            sample.append(frame_ids[text])
        samples.append(sample)
        weights.append(int(count))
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

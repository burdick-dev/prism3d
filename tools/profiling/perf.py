"""Turn `perf script` output for filament-service into the profile Repowise receives.

`fold` reads demangled `perf script` output on stdin and writes folded stacks to stdout.
`diagnostics FILE` prints perf's stderr with repeated addr2line warnings grouped.
`publish FOLDED DIRECTORY` checks the folded profile, encodes it and records where it is.
"""

import argparse
import json
import os
import re
import sys
from collections import Counter
from collections.abc import Iterable, Iterator, Sequence
from dataclasses import dataclass
from pathlib import Path

from tools.profiling.speedscope import FoldedProfileError, folded_stack, speedscope

WORKLOAD = "filament-service check-catalog"
# perf truncates a command name to 15 characters.
COMMAND = re.compile(r"filament-servic(e)?")
FRAME = re.compile(r"\t\s*[0-9A-Fa-f]+\s+")
SOURCE_LINE = re.compile(r"  [^?].*:[0-9]+( \(inlined\))?\s*")
FIRST_RECORD = re.compile(r"addr2line .*: could not read first record")
# A profile with no frame from this source tree cannot be joined to the code.
REQUIRED_SOURCE = "crates/filament/src/"
FORMATS = ("collapsed", "speedscope")


class UnresolvedSourceError(Exception):
    """perf did not resolve any filament catalog source locations."""


@dataclass(frozen=True)
class Published:
    """The profile written for upload."""

    path: Path
    profile_format: str
    samples: int


def samples(lines: Iterable[str]) -> Iterator[list[str]]:
    """Yield the lines of each sample. A blank line ends one."""
    sample: list[str] = []
    for raw in lines:
        line = raw.rstrip("\n")
        if line.strip():
            sample.append(line)
        else:
            yield sample
            sample = []
    yield sample


def frames(sample: Sequence[str]) -> list[str]:
    """One sample's frames, leaf first. Empty when another command, such as the shell, was sampled."""
    found: list[str] = []
    active = False
    for line in sample:
        if COMMAND.fullmatch(line.split()[0]):
            active = True
        elif not active:
            continue
        elif prefix := FRAME.match(line):
            # A semicolon separates frames in the folded format, so it cannot appear inside one.
            found.append(line[prefix.end() :].replace(";", ","))
        elif found and SOURCE_LINE.fullmatch(line):
            found[-1] += f" ({line.strip().removesuffix(' (inlined)')})"
    return found


def fold(lines: Iterable[str]) -> Counter[str]:
    """Fold each filament-service sample's leaf-first call chain into one root-first stack.

    A frame is its symbol, then its source position in parentheses when perf resolved one.
    Samples from other commands, such as the shell running the loop, are left out.
    """
    stacks = (frames(sample) for sample in samples(lines))
    return Counter(";".join(reversed(stack)) for stack in stacks if stack)


def folded_lines(counts: Counter[str]) -> list[str]:
    """Write stacks in a stable order, each followed by its sample count."""
    return [f"{stack} {count}" for stack, count in sorted(counts.items())]


def summarize(lines: Iterable[str]) -> list[str]:
    """Keep other diagnostics as they are, then one line per ELF whose first record could not be read."""
    kept: list[str] = []
    repeated: Counter[str] = Counter()
    for raw in lines:
        line = raw.rstrip("\n")
        if FIRST_RECORD.fullmatch(line):
            repeated[line] += 1
        else:
            kept.append(line)
    grouped = [line if count == 1 else f"{line} ({count} occurrences)" for line, count in repeated.items()]
    return kept + grouped


def publish(folded: Path, directory: Path, profile_format: str) -> Published:
    """Keep the folded profile only if it names filament source, and encode it in the requested format."""
    text = folded.read_text()
    if REQUIRED_SOURCE not in text:
        raise UnresolvedSourceError
    lines = text.splitlines()
    # Refuse a malformed line before the input file moves.
    samples = sum(folded_stack(line, number)[1] for number, line in enumerate(lines, start=1) if line.strip())
    collapsed = directory / "filament-catalog.collapsed"
    folded.replace(collapsed)
    if profile_format != "speedscope":
        return Published(collapsed, profile_format, samples)
    encoded = directory / "filament-catalog.speedscope.json"
    encoded.write_text(json.dumps(speedscope(lines, WORKLOAD), separators=(",", ":")))
    return Published(encoded, profile_format, samples)


def main(argv: Sequence[str]) -> int:
    """Run one step of the profiling workflow."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("fold")
    commands.add_parser("diagnostics").add_argument("file", type=Path)
    publisher = commands.add_parser("publish")
    publisher.add_argument("folded", type=Path)
    publisher.add_argument("directory", type=Path)
    publisher.add_argument("--format", choices=FORMATS, default="collapsed")
    args = parser.parse_args(argv)

    if args.command == "fold":
        print("\n".join(folded_lines(fold(sys.stdin))))
        return 0
    if args.command == "diagnostics":
        print("\n".join(summarize(args.file.read_text().splitlines())), file=sys.stderr)
        return 0
    try:
        published = publish(args.folded, args.directory, args.format)
    except UnresolvedSourceError:
        print("::error::perf did not resolve any filament catalog source locations.")
        return 1
    except FoldedProfileError as error:
        print(f"::error::{error}")
        return 1
    size = published.path.stat().st_size
    print(f"Profile: {published.samples} samples, {size} bytes, {published.profile_format} format")
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as output:
        output.write(f"path={published.path}\nformat={published.profile_format}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

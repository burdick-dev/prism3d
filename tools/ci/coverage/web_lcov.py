"""Complete the web app's LCOV report.

`bun test --coverage` reports only the files a test imports, so a screen with no test would not
count against coverage at all. This rewrites the report's paths from the web directory to the
repository root, and adds every untested source file with each code line at zero hits.

    python3 -m tools.ci.coverage.web_lcov web/coverage/lcov.info
"""

import posixpath
import re
import sys
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path

from tools.process import exit_status

WEB_ROOT = "web"
SOURCE_ROOT = "web/src"

_SOURCE = re.compile(r"\.(ts|tsx)$")
_TEST = re.compile(r"\.(test|d)\.(ts|tsx)$")
_CLOSING = re.compile(r"[}\])];?,?")
_OUTSIDE_WEB = re.compile(r"^SF:(?!web/)(.*)$", re.MULTILINE)
_SOURCE_FILE = re.compile(r"^SF:(.*)$", re.MULTILINE)


@dataclass(frozen=True)
class Record:
    """One source file in an LCOV report: its path and the hit count of each instrumented line."""

    path: str
    lines: tuple[tuple[int, int], ...]


@dataclass(frozen=True)
class Completed:
    """The completed report and the source files no test imported."""

    text: str
    missing: tuple[str, ...]


def parse_lcov(text: str) -> list[Record]:
    """Read the source files and line hits out of an LCOV report."""
    records: list[Record] = []
    path: str | None = None
    lines: list[tuple[int, int]] = []
    for entry in text.splitlines():
        if entry.startswith("SF:"):
            path, lines = entry[3:], []
        elif entry.startswith("DA:"):
            line, _, hits = entry[3:].partition(",")
            lines.append((int(line), int(hits.partition(",")[0])))
        elif entry == "end_of_record" and path is not None:
            records.append(Record(path, tuple(lines)))
            path = None
    return records


def is_source(path: str) -> bool:
    """A production source file. Not a test, test helper, type declaration or `main.tsx`, which only mounts the app."""
    name = posixpath.basename(path)
    test_support = _TEST.search(name) is not None or name == "main.tsx" or "/__tests__/" in path
    return _SOURCE.search(name) is not None and not test_support


def code_lines(source: str) -> list[int]:
    """Lines that hold code: not blank, not only a comment, not only a closing brace."""
    lines: list[int] = []
    in_comment = False
    for number, line in enumerate(source.split("\n"), start=1):
        text = line.strip()
        if in_comment or text.startswith("/*"):
            # Only a comment that opens its line is tracked: `/*` also appears inside globs and patterns.
            in_comment = "*/" not in text
        elif not (text == "" or text.startswith(("//", "*")) or _CLOSING.fullmatch(text)):
            lines.append(number)
    return lines


def untested(path: str, source: str) -> str:
    """The LCOV record for a file no test imports: every code line at zero hits."""
    lines = code_lines(source)
    return "\n".join([f"SF:{path}", *(f"DA:{line},0" for line in lines), f"LF:{len(lines)}", "LH:0", "end_of_record"])


def complete(report: str, sources: Mapping[str, str]) -> Completed:
    """Root the measured paths at the repository and add each unmeasured source file at zero."""
    measured = _OUTSIDE_WEB.sub(lambda match: "SF:" + posixpath.normpath(f"{WEB_ROOT}/{match.group(1)}"), report)
    covered = set(_SOURCE_FILE.findall(measured))
    missing = tuple(path for path in sources if path not in covered)
    text = "\n".join([measured.rstrip(), *(untested(path, sources[path]) for path in missing)]) + "\n"
    return Completed(text, missing)


def source_files(root: Path = Path(SOURCE_ROOT)) -> dict[str, str]:
    """Read every production source file under the web app, keyed by its path from the repository root."""
    paths = sorted(path.as_posix() for path in root.rglob("*") if path.is_file())
    return {path: Path(path).read_text(encoding="utf-8") for path in paths if is_source(path)}


def rewrite(report: Path) -> None:
    """Complete the report in place and name each file counted at zero."""
    completed = complete(report.read_text(encoding="utf-8"), source_files())
    report.write_text(completed.text, encoding="utf-8")
    for path in completed.missing:
        print(f"no test imports {path}; counted at 0%")


def main(argv: Sequence[str]) -> int:
    """Return the exit status for the command line."""
    report = Path(argv[0]) if argv else Path("web/coverage/lcov.info")
    return exit_status(lambda: rewrite(report))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

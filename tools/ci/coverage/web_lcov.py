"""Complete the web app's LCOV report.

`bun test --coverage` reports only the files a test imports, so a screen with no test would not
count against coverage at all. This rewrites the first report's paths from the web directory to the
repository root, appends the Lit elements' report when one is named, and adds every untested source
file with each code line at zero hits.

    python3 -m tools.ci.coverage.web_lcov web/coverage/lcov.info [coverage/lcov.info]
"""

import re
import sys
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path

from tools.ci.coverage.file_floors import WEB_SOURCE_ROOTS, web_source
from tools.process import ToolError, exit_status

_CLOSING = re.compile(r"[}\])];?,?")
# `bun test` in `web/` names its files from there. The elements' report is already rooted at the repository.
_FROM_WEB = re.compile(r"^SF:(src/.*)$", re.MULTILINE)
_OUTSIDE_WEB = re.compile(r"^SF:\.\./((?:apps|host/web|shared/web)/.*)$", re.MULTILINE)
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


def coalesce(report: str) -> str:
    """When both test harnesses import a module, count each of its lines only once."""
    counts: dict[str, dict[int, int]] = {}
    duplicates: set[str] = set()
    for record in parse_lcov(report):
        if record.path in counts:
            duplicates.add(record.path)
        lines = counts.setdefault(record.path, {})
        for line, hits in record.lines:
            lines[line] = lines.get(line, 0) + hits
    sections = []
    for section in report.split("end_of_record"):
        source = _SOURCE_FILE.search(section)
        if source and source[1] not in duplicates:
            sections.append(f"{section.strip()}\nend_of_record")
    for path in sorted(duplicates):
        lines = counts[path]
        covered = sum(hits > 0 for hits in lines.values())
        data = [f"DA:{line},{hits}" for line, hits in sorted(lines.items())]
        sections.append("\n".join([f"SF:{path}", *data, f"LF:{len(lines)}", f"LH:{covered}", "end_of_record"]))
    return "\n".join(sections)


def complete(report: str, sources: Mapping[str, str], elements: str | None = None) -> Completed:
    """Root the reported paths, combine both harnesses' hits, and add each unmeasured source at zero."""
    measured = _FROM_WEB.sub(lambda match: f"SF:web/{match.group(1)}", report)
    measured = _OUTSIDE_WEB.sub(lambda match: f"SF:{match.group(1)}", measured)
    if elements is not None:
        measured = coalesce(f"{measured.rstrip()}\n{elements}")
    covered = set(_SOURCE_FILE.findall(measured))
    missing = tuple(path for path in sources if path not in covered)
    text = "\n".join([measured.rstrip(), *(untested(path, sources[path]) for path in missing)]) + "\n"
    return Completed(text, missing)


def source_files(root: Path = Path()) -> dict[str, str]:
    """Read every production web source file, keyed by its path from the repository root."""
    files = (
        path for pattern in WEB_SOURCE_ROOTS for source in sorted(root.glob(pattern)) for path in source.rglob("*")
    )
    paths = sorted(path.relative_to(root).as_posix() for path in files if path.is_file())
    return {path: (root / path).read_text(encoding="utf-8") for path in paths if web_source(path)}


def rewrite(report: Path, elements: Path | None = None) -> None:
    """Complete the report in place and name each file counted at zero. A named report that is absent is refused."""
    try:
        extra = None if elements is None else elements.read_text(encoding="utf-8")
        measured = report.read_text(encoding="utf-8")
    except OSError as error:
        raise ToolError(f"cannot read {error.filename}") from error
    completed = complete(measured, source_files(), extra)
    report.write_text(completed.text, encoding="utf-8")
    for path in completed.missing:
        print(f"no test imports {path}; counted at 0%")


def main(argv: Sequence[str]) -> int:
    """Return the exit status for the command line."""
    report = Path(argv[0]) if argv else Path("web/coverage/lcov.info")
    elements = Path(argv[1]) if len(argv) > 1 else None
    return exit_status(lambda: rewrite(report, elements))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

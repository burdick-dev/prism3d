"""Partition Rust and Bun LCOV by source owner, keeping coverage measured by any selected test suite."""

import re
from collections.abc import Iterator, Sequence
from dataclasses import dataclass
from pathlib import Path

from tools.ci.coverage.owners import Owner, relative_source
from tools.ci.coverage.web_lcov import coalesce, source_files, untested
from tools.process import ToolError

_LINE_DATA = re.compile(r"DA:[1-9][0-9]*,[0-9]+(?:,.*)?")


@dataclass(frozen=True)
class Record:
    """A validated LCOV file record with its source path and every counter intact."""

    source: str
    counters: tuple[str, ...]

    @property
    def has_lines(self) -> bool:
        return any(line.startswith("DA:") for line in self.counters)

    def render(self, source: str) -> str:
        return "\n".join([f"SF:{source}", *self.counters, "end_of_record", ""])


def records(text: str, label: Path) -> Iterator[Record]:
    """Reject truncated or malformed LCOV before it can be used as coverage evidence."""
    path: str | None = None
    counters: list[str] = []
    for line in text.splitlines():
        if path is None and (not line or line.startswith("TN:")):
            continue
        if path is None and line.startswith("SF:") and line[3:]:
            path = line[3:]
        elif path is not None and line == "end_of_record":
            yield Record(path, tuple(counters))
            path, counters = None, []
        elif path is not None and (
            _LINE_DATA.fullmatch(line) or (":" in line and not line.startswith(("DA:", "SF:", "TN:")))
        ):
            counters.append(line)
        else:
            raise ToolError(f"{label}: malformed LCOV near {line[:100]!r}")
    if path is not None:
        raise ToolError(f"{label}: unfinished LCOV record for {path}")


def read_text(report: Path) -> str:
    try:
        return report.read_text(encoding="utf-8")
    except (OSError, UnicodeError) as error:
        raise ToolError(f"Cannot read LCOV report {report}: {error}") from error


def check_report(text: str, owner: Owner, label: Path) -> None:
    """Check an owner report, not merely its filename or its first source entry."""
    seen: set[str] = set()
    has_lines = False
    for record in records(text, label):
        path = record.source
        if relative_source(path) != path or not owner.owns(path):
            raise ToolError(f"{label}: {path} does not belong to {owner.flag}")
        if path in seen:
            raise ToolError(f"{label}: duplicate LCOV source {path}")
        seen.add(path)
        has_lines |= record.has_lines
    if not has_lines:
        raise ToolError(f"{label}: {owner.flag} has no LCOV line data")


def partition(
    owners: Sequence[Owner], inputs: Sequence[Path], workspace: Path, *, allow_empty: frozenset[Path] = frozenset()
) -> dict[Owner, list[str]]:
    """Keep measured paths from selected owners and normalize LLVM paths back to the repo root."""
    result: dict[Owner, list[str]] = {owner: [] for owner in owners}
    for report in inputs:
        has_lines = False
        for record in records(read_text(report), report):
            has_lines |= record.has_lines
            source = relative_source(record.source, workspace)
            if source is not None:
                owner = next((owner for owner in owners if owner.owns(source)), None)
                if owner is not None:
                    result[owner].append(record.render(source))
        if not has_lines and report not in allow_empty:
            raise ToolError(f"{report}: no LCOV line data")
    return result


def assemble_web(owner: Owner, measured: Sequence[str], repo: Path) -> str:
    """Deduplicate files observed in multiple Bun runs, then count unimported production sources at zero."""
    joined = coalesce("".join(measured))
    covered = {record.source for record in records(joined, Path(owner.flag))}
    sources = source_files(repo, roots=owner.roots)
    return "\n".join([joined, *(untested(path, text) for path, text in sources.items() if path not in covered), ""])

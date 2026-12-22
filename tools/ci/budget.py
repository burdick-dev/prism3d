"""Compare measured counts with a budget that may only shrink."""

from collections.abc import Callable, Iterable, Mapping
from dataclasses import dataclass
from enum import Enum
from pathlib import Path

# What was measured: a rule name and a repository-relative path.
Key = tuple[str, str]

HEADER = """\
# Counts allowed over each rule's limit: rule, file, count.
# An entry may only go down, and is removed once the file is within the limit.
# `python3 -m tools.ci.ratchet <group> --update` lowers and removes entries. Nothing raises or adds one.
"""


class Kind(Enum):
    """Why a measurement does not match the budget."""

    OVER_LIMIT = "over the limit with no budget entry"
    GREW = "above its budget entry"
    SHRANK = "below its budget entry, which must be lowered"
    CLEARED = "within the limit, so its budget entry must be removed"


@dataclass(frozen=True)
class Finding:
    """One file that breaks one rule, or one budget entry that is out of date."""

    kind: Kind
    rule: str
    path: str
    count: int
    limit: int
    allowed: int | None = None

    @property
    def fixed_by_update(self) -> bool:
        """Whether lowering or removing the entry settles it. Growth never is."""
        return self.kind in (Kind.SHRANK, Kind.CLEARED)


class BudgetFormatError(Exception):
    """A budget line that is not `rule path count`."""

    def __init__(self, line_number: int) -> None:
        super().__init__(f"budget line {line_number} is not `rule path count`")
        self.line_number = line_number


def parse(text: str) -> dict[Key, int]:
    """Read budget entries, ignoring comments and blank lines."""
    entries: dict[Key, int] = {}
    for number, line in enumerate(text.splitlines(), start=1):
        fields = line.split()
        if not fields or fields[0].startswith("#"):
            continue
        if len(fields) != 3 or not fields[2].isdecimal() or (fields[0], fields[1]) in entries:
            raise BudgetFormatError(number)
        entries[fields[0], fields[1]] = int(fields[2])
    return entries


def render(entries: Mapping[Key, int]) -> str:
    """Write entries in a stable order so a change shows as a small diff."""
    lines = [f"{rule} {path} {count}" for (rule, path), count in sorted(entries.items())]
    return HEADER + "".join(line + "\n" for line in lines)


def compare(
    counts: Mapping[Key, int],
    budget: Mapping[Key, int],
    limit: Callable[[str, str], int],
) -> list[Finding]:
    """Judge every measurement and every budget entry. An empty list means the budget is exact.

    `counts` holds what was measured for the rules being checked. `budget` holds only those rules' entries.
    A file that was not measured counts as zero, so an entry for a deleted file must be removed.
    """
    findings = []
    for rule, path in sorted(counts.keys() | budget.keys()):
        count = counts.get((rule, path), 0)
        allowed = budget.get((rule, path))
        ceiling = limit(rule, path)
        if allowed is None:
            if count > ceiling:
                findings.append(Finding(Kind.OVER_LIMIT, rule, path, count, ceiling))
        elif count > allowed:
            findings.append(Finding(Kind.GREW, rule, path, count, ceiling, allowed))
        elif count <= ceiling:
            findings.append(Finding(Kind.CLEARED, rule, path, count, ceiling, allowed))
        elif count < allowed:
            findings.append(Finding(Kind.SHRANK, rule, path, count, ceiling, allowed))
    return findings


def lowered(budget: Mapping[Key, int], findings: Iterable[Finding]) -> dict[Key, int]:
    """Apply what `--update` may: lower an entry that shrank and drop one that cleared. Never raise or add."""
    updated = dict(budget)
    for finding in findings:
        if finding.kind is Kind.SHRANK:
            updated[finding.rule, finding.path] = finding.count
        elif finding.kind is Kind.CLEARED:
            del updated[finding.rule, finding.path]
    return updated


def check(
    path: Path,
    rules: frozenset[str],
    counts: Mapping[Key, int],
    limit: Callable[[str, str], int],
    update: bool,
) -> list[Finding]:
    """Check one group of rules against the budget file, rewriting it first when asked to update."""
    entries = parse(path.read_text())
    ours = {key: allowed for key, allowed in entries.items() if key[0] in rules}
    findings = compare(counts, ours, limit)
    if update and any(finding.fixed_by_update for finding in findings):
        others = {key: allowed for key, allowed in entries.items() if key[0] not in rules}
        path.write_text(render(others | lowered(ours, findings)))
        findings = [finding for finding in findings if not finding.fixed_by_update]
    return findings

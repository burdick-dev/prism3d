"""Read stable Cargo/libtest output, binding each harness to a verified Cargo artifact."""

import re
from collections import Counter
from collections.abc import Iterable, Iterator, Mapping
from pathlib import Path

from tools.ci.rwx_results import SCHEMA, Document, InvalidResultsError

RUNNING = re.compile(r"\s*Running .+ \((.+)\)")
CASE = re.compile(r"test ([\w:#]+)(?: - should panic)? \.\.\. (ok|FAILED|ignored)(?:, .*)?")
SUMMARY = re.compile(r"test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; .*")
KINDS = {"ok": "successful", "FAILED": "failed", "ignored": "skipped"}


def harness(lines: Iterator[str]) -> Iterator[tuple[str, str]]:
    """Consume exactly one complete libtest run. Ignore captured output after the failures heading."""
    failures = False
    counts: Counter[str] = Counter()
    for line in lines:
        if line == "failures:":
            failures = True
        if summary := SUMMARY.fullmatch(line):
            if tuple(counts[kind] for kind in KINDS) != tuple(map(int, summary.groups())):
                raise InvalidResultsError
            return
        if not failures and (match := CASE.fullmatch(line)):
            name, status = match.groups()
            counts[status] += 1
            yield name, KINDS[status]
    raise InvalidResultsError


def rust_results(suite: str, binaries: Mapping[str, str], lines: Iterable[str], *, success: bool) -> Document:
    """Cargo stops on the first failed harness. Only successful runs must include every binary."""
    remaining = dict(binaries)
    tests = []
    stream = iter(lines)
    for line in stream:
        if not (header := RUNNING.fullmatch(line)):
            continue
        binary = remaining.pop(Path(header[1]).name)
        for name, kind in harness(stream):
            tests.append(
                {
                    "name": f"{suite} {binary} {name}",
                    # --report-time is nightly-only. The measured binary time stays in the task log.
                    "attempt": {"status": {"kind": kind}, "durationInNanoseconds": None},
                }
            )
    if success and remaining:
        raise InvalidResultsError
    framework = {"language": "other", "kind": "other", "providedLanguage": "Rust", "providedKind": "libtest"}
    return {"$schema": SCHEMA, "framework": framework, "tests": tests}

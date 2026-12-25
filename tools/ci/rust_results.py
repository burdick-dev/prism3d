"""Read stable Cargo/libtest output, binding each harness to a verified Cargo artifact."""

import re
from collections import Counter
from collections.abc import Iterable, Mapping
from pathlib import Path

from tools.ci.rwx_results import SCHEMA, Document, InvalidResultsError

RUNNING = re.compile(r"\s*Running .+ \((.+)\)")
CASE = re.compile(r"test ([\w:#]+)(?: - should panic)? \.\.\. (ok|FAILED|ignored)(?:, .*)?")
SUMMARY = re.compile(r"test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; .*")
KINDS = {"ok": "successful", "FAILED": "failed", "ignored": "skipped"}


def rust_results(suite: str, binaries: Mapping[str, str], lines: Iterable[str], *, success: bool) -> Document:
    """Ignore captured failure bodies. Never turn them or a truncated binary into extra tests."""
    remaining = dict(binaries)
    tests = []
    binary = None
    failures = False
    counts: Counter[str] = Counter()
    for line in lines:
        if binary is None:
            if header := RUNNING.fullmatch(line):
                binary = remaining.pop(Path(header[1]).name)
                failures = False
            continue
        if line == "failures:":
            failures = True
        if summary := SUMMARY.fullmatch(line):
            if tuple(counts[kind] for kind in KINDS) != tuple(map(int, summary.groups())):
                raise InvalidResultsError
            binary = None
            counts.clear()
        elif not failures and (match := CASE.fullmatch(line)):
            name, status = match.groups()
            counts[status] += 1
            tests.append(
                {
                    "name": f"{suite} {binary} {name}",
                    # --report-time is nightly-only. The measured binary time stays in the task log.
                    "attempt": {"status": {"kind": KINDS[status]}, "durationInNanoseconds": None},
                }
            )
    if binary is not None or (success and remaining):
        raise InvalidResultsError
    framework = {"language": "other", "kind": "other", "providedLanguage": "Rust", "providedKind": "libtest"}
    return {"$schema": SCHEMA, "framework": framework, "tests": tests}

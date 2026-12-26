"""Hold each changed production file to its own coverage floor, using Codecov's unrounded hit counts."""

import os
import re
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path

from tools.ci.pr_merge import MergeComparison
from tools.process import ToolError, output


@dataclass(frozen=True)
class Totals:
    """Covered and coverable lines, compared as an exact ratio and never as a rounded percentage."""

    hits: int
    lines: int


@dataclass(frozen=True)
class FileReport:
    """One file in a Codecov commit report. Totals are absent when Codecov sent none."""

    name: str
    totals: Totals | None


@dataclass(frozen=True)
class Change:
    """A production file the pull request added or changed, with its path on the base when it existed there."""

    path: str
    previous: str | None = None


@dataclass(frozen=True)
class FileFailure:
    """A changed file below its floor. Without totals, Codecov reported nothing for the file."""

    path: str
    actual: Totals | None = None
    required: Totals | None = None


class InvalidTotalsError(ToolError):
    """Codecov's totals for a file or the project are missing or impossible."""

    def __init__(self, label: str, *, missing: bool) -> None:
        super().__init__(f"{'Missing' if missing else 'Invalid'} Codecov totals for {label}")
        self.label = label
        self.missing = missing


class FileFloorsError(ToolError):
    """At least one changed file is below its floor."""

    def __init__(self, failures: Sequence[FileFailure], count: int) -> None:
        super().__init__("\n".join([title(len(failures), count), *details(failures)]))
        self.failures = tuple(failures)
        self.count = count


FLOOR = Totals(hits=90, lines=100)
TARGET = Totals(hits=95, lines=100)

_RUST_SOURCE = re.compile(
    r"(?:(?:crates|shared)/[^/]+|(?:host|observations|storage)/service|apps/[^/]+/service)/src/.*\.rs", re.DOTALL
)
_RUST_TEST = re.compile(r"[/_]tests(?:\.rs$|/)")
WEB_SOURCE_ROOTS = ("apps/*/web/src", "host/web/src", "shared/web/src")
_WEB_SOURCE = re.compile(r"(?:apps/[^/]+/web|host/web|shared/web)/src/.*\.tsx?", re.DOTALL)
_WEB_TEST = re.compile(r"\.(?:test|d)\.tsx?$")
# Entry points only mount an app; the Playwright scenarios run them.
_WEB_ENTRY = re.compile(r"/main\.tsx$|^host/web/src/main\.ts$")
# #729 moves these covered modules out of the former release package. Keep their base measurements.
_MOVED_RELEASE = re.compile(r"web/src/(?:app-path|release/(?:document|transport)|workshop-(?:release|route))\.ts")


def glob_pattern(glob: str) -> re.Pattern[str]:
    """Compile a Codecov ignore glob: `*` stays inside one folder, `**` crosses folders, `**/` may match none."""
    parts: list[str] = []
    index = 0
    while index < len(glob):
        if glob.startswith("**/", index):
            parts.append("(?:.*/)?")
            index += 3
        elif glob.startswith("**", index):
            parts.append(".*")
            index += 2
        elif glob[index] == "*":
            parts.append("[^/]*")
            index += 1
        elif glob[index] == "?":
            parts.append("[^/]")
            index += 1
        else:
            parts.append(re.escape(glob[index]))
            index += 1
    return re.compile("".join(parts), re.DOTALL)


def web_source(path: str) -> bool:
    """A production web source file: not a test, test helper, type declaration or entry point."""
    support = "/__tests__/" in path or _WEB_TEST.search(path) is not None or _WEB_ENTRY.search(path) is not None
    return _WEB_SOURCE.fullmatch(path) is not None and not support


def _production(path: str, ignored: Sequence[re.Pattern[str]]) -> bool:
    """Match the production sources instrumented by cargo-llvm-cov and the web LCOV completion."""
    if any(pattern.fullmatch(path) for pattern in ignored):
        return False
    if _RUST_SOURCE.fullmatch(path):
        return _RUST_TEST.search(path) is None
    return web_source(path)


def changed_sources(diff: str, ignore: Sequence[str]) -> list[Change]:
    """Read `git diff --name-status -z` records and keep the production files, with a rename's old path."""
    ignored = [glob_pattern(pattern) for pattern in ignore]
    fields = diff.split("\0")
    changes: list[Change] = []
    index = 0
    while index < len(fields) - 1:
        status = fields[index]
        old = fields[index + 1]
        index += 2
        path = old
        if status.startswith("R"):
            path = fields[index]
            index += 1
        if not _production(path, ignored):
            continue
        existing = status != "A" and (
            _production(old, ignored) or (status.startswith("R") and _MOVED_RELEASE.fullmatch(old) is not None)
        )
        changes.append(Change(path, old) if existing else Change(path))
    return changes


def pr_sources(merge: MergeComparison, ignore: Sequence[str], cwd: Path | None = None) -> list[Change]:
    """List the production files changed between the tested merge tree and its base."""
    options = ["--name-status", "-z", "--find-renames", "--diff-filter=AMRT"]
    command = ["git", "diff", *options, merge.base_sha, merge.merge_sha, "--"]
    return changed_sources(output(command, cwd=cwd), ignore)


def checked_totals(totals: Totals | None, label: str) -> Totals:
    """Return totals that can be compared, or refuse missing and impossible ones."""
    if totals is None:
        raise InvalidTotalsError(label, missing=True)
    if totals.lines <= 0 or totals.hits < 0 or totals.hits > totals.lines:
        raise InvalidTotalsError(label, missing=False)
    return totals


def below(actual: Totals, required: Totals) -> bool:
    """Compare two ratios exactly, by cross-multiplying."""
    return actual.hits * required.lines < required.hits * actual.lines


def minimum(previous: str | None, baseline: Mapping[str, Totals | None]) -> Totals:
    """A new or unmeasured file needs 95%. An existing one keeps what it had, between 90% and 95%."""
    if previous is None or previous not in baseline:
        return TARGET
    prior = checked_totals(baseline[previous], previous)
    if not below(prior, TARGET):
        return TARGET
    return FLOOR if below(prior, FLOOR) else prior


def needs_baseline(changes: Sequence[Change], head: Sequence[FileReport]) -> bool:
    """Only an existing file below 95% needs the base report. No history can raise the requirement above 95%."""
    existing = {change.path for change in changes if change.previous is not None}
    return any(file.name in existing and below(checked_totals(file.totals, file.name), TARGET) for file in head)


def file_coverage(
    changes: Sequence[Change], head: Sequence[FileReport], base: Sequence[FileReport]
) -> list[FileFailure]:
    """Judge each changed file on its own totals. Another file's coverage never makes up for it."""
    current = {file.name: file.totals for file in head}
    baseline = {file.name: file.totals for file in base}
    failures: list[FileFailure] = []
    for change in changes:
        if current.get(change.path) is None:
            failures.append(FileFailure(change.path))
            continue
        actual = checked_totals(current[change.path], change.path)
        required = minimum(change.previous, baseline)
        if below(actual, required):
            failures.append(FileFailure(change.path, actual, required))
    return failures


def _display(totals: Totals) -> str:
    percent = f"{100 * totals.hits / totals.lines:.2f}".rstrip("0").rstrip(".")
    return f"{percent}% ({totals.hits}/{totals.lines})"


def title(failed: int, count: int) -> str:
    """The one-line result of the whole-file check."""
    return f"Whole-file coverage: {failed} of {count} changed source files failed"


def details(failures: Sequence[FileFailure]) -> list[str]:
    """One indented line per failing file, safe to put in a Markdown summary."""
    lines: list[str] = []
    for failure in failures:
        if failure.actual is None or failure.required is None:
            text = f"{failure.path}: missing Codecov file coverage"
        else:
            text = f"{failure.path}: {_display(failure.actual)}, requires {_display(failure.required)}"
        lines.append("    " + re.sub(r"[\r\n]", " ", text))
    return lines


def report_file_coverage(failures: Sequence[FileFailure], count: int, summary: Path | None = None) -> None:
    """List every failure in the job summary, then fail the gate when there is one."""
    if summary is None and os.environ.get("GITHUB_STEP_SUMMARY"):
        summary = Path(os.environ["GITHUB_STEP_SUMMARY"])
    heading = title(len(failures), count)
    if summary is not None:
        with summary.open("a", encoding="utf-8") as file:
            file.write(f"### {heading}\n\n" + "\n".join(details(failures)) + "\n")
    if failures:
        raise FileFloorsError(failures, count)
    print(heading)

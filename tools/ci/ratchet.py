"""Fail when a file breaks a rule more than the budget allows. The budget may only shrink.

`source` reads the checkout: file length, assertions that search text, and `as unknown as`.
`clippy` runs Clippy on production code with lints the guide names but the build does not yet deny.
"""

import argparse
import fnmatch
import json
import posixpath
import re
import subprocess
import sys
from collections import Counter
from collections.abc import Iterable, Iterator, Sequence
from pathlib import Path
from typing import Any

from tools.ci.budget import BudgetFormatError, Finding, Key, Kind, check
from tools.process import ROOT

BUDGET = Path(__file__).with_name("ratchet.txt")

LINES = "lines"
TEXT_ASSERT = "text-assert"
DOUBLE_ASSERTION = "as-unknown-as"
SOURCE_RULES = frozenset({LINES, TEXT_ASSERT, DOUBLE_ASSERTION})

# Compiler options from docs/development/typescript.md that existing code does not pass yet.
TSC_FLAGS = (
    "noUncheckedIndexedAccess",
    "exactOptionalPropertyTypes",
    "noPropertyAccessFromIndexSignature",
    "noImplicitReturns",
)
TSC_RULES = frozenset(f"tsc::{flag}" for flag in TSC_FLAGS)
# Each folder with a tsconfig.json. Between them they include every TypeScript source.
TSC_PROJECTS = ("web", "shared/web", "e2e")
TSC_ERROR = re.compile(r"(.+?)\((\d+),(\d+)\): error TS\d+: ")

# Lints from docs/development/rust.md, measured on production code only (no test targets).
CLIPPY_RULES = frozenset(
    {
        "clippy::unwrap_used",
        "clippy::panic",
        "clippy::todo",
        "clippy::unimplemented",
        "clippy::dbg_macro",
        "clippy::print_stdout",
        "clippy::print_stderr",
        "clippy::cast_possible_truncation",
        "clippy::cast_possible_wrap",
        "clippy::cast_sign_loss",
        "clippy::cast_precision_loss",
        "clippy::map_err_ignore",
        "clippy::allow_attributes",
        "clippy::allow_attributes_without_reason",
    }
)

# The longest a source file may be. Tests are exempt.
WEB_ROOTS = ("web/src", "apps/*/web", "host/web", "shared/web")
WEB_LIMITS = ((".ts", 250), (".tsx", 250), (".css", 300))
WEB_LINE_LIMITS = tuple((f"{root}/*{extension}", lines) for root in WEB_ROOTS for extension, lines in WEB_LIMITS)
LINE_LIMITS = (
    ("crates/*/src/*.rs", 400),
    ("host/service/src/*.rs", 400),
    *WEB_LINE_LIMITS,
)
TEST_PATHS = ("*/tests/*", "*/__tests__/*", "*.test.ts", "*.test.tsx", "*.spec.ts", "*tests.rs", "*_test.rs")

# A comment with this marker and a reason exempts the line: the two cases testing.md allows.
ALLOWED = "allow-text-assert:"
RUST_TEXT_SEARCH = re.compile(
    r'\.(?:contains|starts_with|ends_with)\(\s*&?(?:"|format!)|\.to_string\(\)\.(?:contains|starts_with|ends_with)\('
)
# Everything from a production file's inline test module to its end is test code.
INLINE_TESTS = re.compile(r"#\[cfg\(test\)\]\s*mod \w+\s*\{")
WEB_TEXT_SEARCH = re.compile(r"\.toContain\(\s*[\"'`]|\.(?:toMatch|toContainText|toHaveText|toHaveTextContent)\(")


def is_test(path: str) -> bool:
    """Say whether a path is test code by where it is or what it is called."""
    return any(fnmatch.fnmatchcase(path, pattern) for pattern in TEST_PATHS)


def line_limit(path: str) -> int | None:
    """Give a file's length limit, or None when its length is not limited."""
    if is_test(path):
        return None
    return next((limit for pattern, limit in LINE_LIMITS if fnmatch.fnmatchcase(path, pattern)), None)


def limit(rule: str, path: str) -> int:
    """Give the most a file may have of a rule before it needs a budget entry."""
    if rule != LINES:
        return 0
    # A file whose length is not limited is not measured, so an entry for it reads as cleared.
    return line_limit(path) or 0


def rust_lines(path: str, text: str) -> list[str]:
    """The lines that can hold a test's text search: all of a test, else assertions and the inline test module."""
    if is_test(path):
        return text.splitlines()
    inline = INLINE_TESTS.search(text)
    production, tests = (text[: inline.start()], text[inline.start() :]) if inline else (text, "")
    return [line for line in production.splitlines() if "assert" in line] + tests.splitlines()


def text_assertions(path: str, text: str) -> int:
    """Count assertions that search a string instead of comparing a value."""
    if path.endswith(".rs"):
        lines = rust_lines(path, text)
        pattern = RUST_TEXT_SEARCH
    elif is_test(path) and path.endswith((".ts", ".tsx")):
        lines = text.splitlines()
        pattern = WEB_TEXT_SEARCH
    else:
        return 0
    return sum(1 for line in lines if pattern.search(line) and ALLOWED not in line)


def double_assertions(path: str, text: str) -> int:
    """Count `as unknown as` in production web code. A test stand-in may use it."""
    if is_test(path) or not path.startswith("web/src/") or not path.endswith((".ts", ".tsx")):
        return 0
    return text.count("as unknown as")


def measure_source(files: Iterable[tuple[str, str]]) -> dict[Key, int]:
    """Measure every source rule on each (path, text) pair. Zero counts are left out."""
    counts: dict[Key, int] = {}
    for path, text in files:
        measured = {
            LINES: len(text.splitlines()) if line_limit(path) is not None else 0,
            TEXT_ASSERT: text_assertions(path, text),
            DOUBLE_ASSERTION: double_assertions(path, text),
        }
        counts.update({(rule, path): count for rule, count in measured.items() if count})
    return counts


def diagnostics(messages: Iterable[str]) -> Iterator[dict[str, Any]]:
    """Yield each compiler diagnostic among Cargo's JSON messages."""
    for line in messages:
        if line.startswith("{"):
            message = json.loads(line)
            if message.get("reason") == "compiler-message":
                yield message["message"]


def positions(diagnostic: dict[str, Any]) -> Iterator[tuple[str, int, int]]:
    """Yield where a diagnostic points in this workspace. A dependency's path is absolute."""
    for span in diagnostic["spans"]:
        if span["is_primary"] and not Path(span["file_name"]).is_absolute():
            yield span["file_name"], span["line_start"], span["column_start"]


def measure_clippy(messages: Iterable[str]) -> dict[Key, int]:
    """Count each ratcheted lint per file from Cargo's JSON messages, once per source position."""
    seen: set[tuple[str, str, int, int]] = set()
    for diagnostic in diagnostics(messages):
        rule = (diagnostic.get("code") or {}).get("code")
        if rule in CLIPPY_RULES:
            seen.update((rule, *position) for position in positions(diagnostic))
    return dict(Counter((rule, path) for rule, path, _, _ in seen))


class TscFailedError(Exception):
    """The compiler did not finish checking a project, as when its packages are not installed or it was stopped."""

    def __init__(self, project: str, detail: str) -> None:
        super().__init__(f"tsc could not check {project}: {detail}")
        self.project = project


def tsc_errors(project: str, status: int, lines: Iterable[str]) -> list[tuple[str, int, int]]:
    """Read one compiler run's errors as (path, line, column). An unfinished run is refused, not read as fewer."""
    found: list[tuple[str, int, int]] = []
    for line in lines:
        if line.startswith("error TS"):
            raise TscFailedError(project, line)
        if error := TSC_ERROR.match(line):
            # The compiler names a file from the project's folder; two projects can include the same file.
            found.append((posixpath.normpath(f"{project}/{error[1]}"), int(error[2]), int(error[3])))
    # The compiler exits 0 with nothing to report and 1 or 2 when it reports errors.
    if status != 0 and not (status in (1, 2) and found):
        raise TscFailedError(project, f"exit status {status}")
    return found


def measure_tsc(runs: Iterable[tuple[str, str, int, Iterable[str]]]) -> dict[Key, int]:
    """Count the errors each flag adds per file, from (flag, project, exit status, output), once per position."""
    seen = {
        (f"tsc::{flag}", *position)
        for flag, project, status, lines in runs
        for position in tsc_errors(project, status, lines)
    }
    return dict(Counter((rule, path) for rule, path, _, _ in seen))


def tracked_sources() -> Iterable[tuple[str, str]]:
    """Yield every tracked Rust, TypeScript and CSS source with its text."""
    patterns = ["crates/*.rs", "host/service/*.rs", "e2e/*.ts", *(pattern for pattern, _ in WEB_LINE_LIMITS)]
    listed = subprocess.run(["git", "ls-files", "-z", *patterns], cwd=ROOT, capture_output=True, text=True, check=True)
    for path in filter(None, listed.stdout.split("\0")):
        yield path, (ROOT / path).read_text()


def run_clippy() -> Iterable[str]:
    """Run Clippy on the workspace's libraries and binaries with the ratcheted lints as warnings."""
    flags = [flag for rule in sorted(CLIPPY_RULES) for flag in ("-W", rule)]
    command = ["cargo", "clippy", "--workspace", "--locked", "--message-format=json", "--", *flags]
    result = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True)
    return result.stdout.splitlines()


def run_tsc() -> Iterator[tuple[str, str, int, list[str]]]:
    """Type-check every project once per flag, keeping each run's exit status."""
    for project in TSC_PROJECTS:
        for flag in TSC_FLAGS:
            command = ["bunx", "tsc", "--noEmit", "--pretty", "false", "-p", ".", f"--{flag}"]
            result = subprocess.run(command, cwd=ROOT / project, stdout=subprocess.PIPE, text=True, check=False)
            yield flag, project, result.returncode, result.stdout.splitlines()


def measured(group: str) -> tuple[frozenset[str], dict[Key, int]]:
    """Measure one group of rules in this checkout."""
    if group == "source":
        return SOURCE_RULES, measure_source(tracked_sources())
    if group == "clippy":
        return CLIPPY_RULES, measure_clippy(run_clippy())
    return TSC_RULES, measure_tsc(run_tsc())


def describe(finding: Finding) -> str:
    """Say what to do about one finding in one line."""
    subject = f"{finding.path}: {finding.rule} is {finding.count}"
    if finding.kind is Kind.OVER_LIMIT:
        return f"{subject}; the limit is {finding.limit}. Fix it; the budget does not take new entries."
    if finding.kind is Kind.GREW:
        return f"{subject}; its budget is {finding.allowed}. Fix what was added."
    if finding.kind is Kind.SHRANK:
        return f"{subject}, down from {finding.allowed}. Lower its entry with --update."
    return f"{subject}, within the limit of {finding.limit}. Remove its entry with --update."


def main(argv: Sequence[str]) -> int:
    """Check one group of rules against the budget."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("group", choices=["source", "clippy", "tsc"])
    parser.add_argument("--update", action="store_true", help="lower and remove budget entries that are out of date")
    parser.add_argument("--budget", type=Path, default=BUDGET)
    args = parser.parse_args(argv)
    try:
        rules, counts = measured(args.group)
        findings = check(args.budget, rules, counts, limit, args.update)
    except (BudgetFormatError, TscFailedError, OSError, subprocess.CalledProcessError) as error:
        print(error, file=sys.stderr)
        return 1
    for finding in findings:
        print(describe(finding), file=sys.stderr)
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

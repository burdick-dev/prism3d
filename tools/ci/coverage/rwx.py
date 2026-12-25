"""Enforce coverage on RWX's tested merge. Only untouched owners can borrow Main's measurements."""

import os
import re
import sys
from collections.abc import Mapping, Sequence
from pathlib import Path

from tools.ci.coverage import codecov
from tools.ci.coverage.file_floors import (
    Change,
    FileReport,
    Totals,
    checked_totals,
    file_coverage,
    glob_pattern,
    needs_baseline,
    pr_sources,
    report_file_coverage,
)
from tools.ci.coverage.owners import Owner, read_owners, select
from tools.ci.coverage.reports import validated
from tools.ci.coverage.web_lcov import parse_lcov
from tools.ci.pr_merge import MergeComparison, tested_merge
from tools.process import ToolError, exit_status, output

Lines = dict[int, bool]


def measurements(reports: Mapping[Owner, str], ignore: Sequence[str]) -> dict[str, Lines]:
    ignored = [glob_pattern(pattern) for pattern in ignore]
    files = {}
    for owner, text in reports.items():
        count = 0
        for record in parse_lcov(text):
            if not record.lines or any(pattern.fullmatch(record.path) for pattern in ignored):
                continue
            lines = {number: hits > 0 for number, hits in record.lines}
            if record.path in files or len(lines) != len(record.lines):
                raise ToolError(f"Duplicate coverage evidence: {record.path}")
            files[record.path] = lines
            count += len(lines)
        if not count:
            raise ToolError(f"No eligible coverage for {owner.flag}")
        print(f"{owner.flag}: {count} measured lines")
    return files


def changed_lines(merge: MergeComparison, change: Change, measured: Lines) -> Lines:
    """Compare blobs directly so names with spaces and detected renames need no diff header parsing."""
    if change.previous is None:
        return measured
    before = f"{merge.base_sha}:{change.previous}"
    after = f"{merge.merge_sha}:{change.path}"
    diff = output(["git", "diff", "--no-ext-diff", "--no-textconv", "--text", "-U0", before, after])
    changed = {}
    for start, count in re.findall(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@", diff, re.MULTILINE):
        for number in range(int(start), int(start) + int(count or 1)):
            if number in measured:
                changed[number] = measured[number]
    return changed


def patch_coverage(merge: MergeComparison, changes: Sequence[Change], files: Mapping[str, Lines], target: str) -> None:
    required = codecov.percentage(target)
    hits = lines = 0
    for change in changes:
        patch = changed_lines(merge, change, files[change.path])
        lines += len(patch)
        hits += sum(patch.values())
        missed = [str(number) for number, hit in patch.items() if not hit]
        if missed:
            print(f"Uncovered patch lines in {change.path}: {', '.join(missed)}")
    if not lines:
        print("RWX patch: no changed executable lines")
        return
    print(f"RWX patch: {hits}/{lines} lines, required {target}")
    if hits * 100 < lines * required:
        raise ToolError(f"RWX patch below {target}")


def total(files: Sequence[FileReport]) -> Totals:
    measurements = [checked_totals(file.totals, file.name) for file in files]
    return Totals(sum(item.hits for item in measurements), sum(item.lines for item in measurements))


def baseline(repository: str, sha: str, flags: Sequence[str], fetch: codecov.Fetch) -> Sequence[FileReport]:
    """Use the same exact-base retry window as the publisher. Never read this PR's Codecov status."""
    commits = codecov.commits_endpoint(repository)
    files: list[FileReport] = []

    def probe() -> codecov.Pending | None:
        if pending := codecov.pending_baseline(fetch, commits, sha, flags):
            return pending
        report = codecov.parse_report(fetch(f"{commits}/{sha}/", None))
        measured = codecov.report_files(report, sha)
        if measured is None:
            return codecov.Pending(codecov.Stage.BASE_REPORT, f"waiting for {sha}")
        if len({f.name for f in measured}) != len(measured) or total(measured) != report.totals:
            raise ToolError(f"Inconsistent Main file totals for {sha}")
        files.extend(measured)
        return None

    codecov.wait_for_results(
        f"RWX coverage baseline {sha}",
        probe,
        lambda: codecov.active_main_run(fetch, repository, sha),
        wait=codecov.wait_for,
    )
    return files


def carryforward(base: Sequence[FileReport], omitted: Sequence[Owner]) -> list[FileReport]:
    carried = []
    for owner in omitted:
        files = [file for file in base if owner.owns(file.name)]
        if not files:
            raise ToolError(f"Missing Main coverage for {owner.flag}")
        carried.extend(files)
    return carried


def evaluate(env: Mapping[str, str], fetch: codecov.Fetch = codecov.http_get) -> None:
    merge = tested_merge(env)
    configured = read_owners()
    selected = select(env["COVERAGE_OWNERS"], configured)
    omitted = [owner for owner in configured.values() if owner not in selected]
    settings = codecov.read_settings()
    changes = pr_sources(merge, settings.ignore)
    codecov.require_changed_owners(changes, selected)
    files = measurements(validated(Path(env["REPORTS_DIR"]), selected), settings.ignore)
    head = [FileReport(path, Totals(sum(lines.values()), len(lines))) for path, lines in files.items()]
    base: Sequence[FileReport] = ()
    if omitted or needs_baseline(changes, head):
        base = baseline(env["GITHUB_REPOSITORY"], merge.base_sha, list(configured), fetch)
    report_file_coverage(file_coverage(changes, head, base), len(changes))
    patch_coverage(merge, changes, files, settings.patch_target)
    totals = total(head + carryforward(base, omitted))
    print(f"RWX project: {totals.hits}/{totals.lines} lines, required {settings.project_target}")
    codecov.require_project(totals, settings.project_target)


if __name__ == "__main__":
    sys.exit(exit_status(lambda: evaluate(os.environ)))

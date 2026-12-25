"""Enforce coverage on RWX's tested merge. Only untouched owners can borrow Main's measurements."""

import hashlib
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
from tools.ci.coverage.reports import entries, validated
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


def file_reports(files: Mapping[str, Lines]) -> list[FileReport]:
    return [FileReport(path, Totals(sum(lines.values()), len(lines))) for path, lines in files.items()]


def baseline(root: Path, sha: str, owners: Sequence[Owner], ignore: Sequence[str]) -> list[FileReport]:
    """Verify the complete Main artifact against the merge, never against a moving branch tip."""
    entries(root, {"commit", "checksums", "reports"})
    for name in ("commit", "checksums"):
        if not (root / name).is_file() or (root / name).is_symlink():
            raise ToolError(f"Invalid Main coverage {name} for {sha}")
    commit = (root / "commit").read_bytes()
    if commit != f"{sha}\n".encode():
        raise ToolError(f"Expected Main coverage for first parent {sha}")
    reports = validated(root / "reports", owners)
    # Derive paths from the validated owner set, never follow filenames supplied by the artifact.
    contents = {"commit": commit, **{f"reports/{owner.flag}.lcov": text.encode() for owner, text in reports.items()}}
    expected = "".join(f"{hashlib.sha256(data).hexdigest()}  {path}\n" for path, data in sorted(contents.items()))
    if (root / "checksums").read_bytes() != expected.encode():
        raise ToolError(f"Inconsistent Main coverage checksums for {sha}")
    print(f"Verified RWX Main coverage for {sha}: {len(reports)} owners")
    return file_reports(measurements(reports, ignore))


def carryforward(base: Sequence[FileReport], omitted: Sequence[Owner]) -> list[FileReport]:
    carried = []
    for owner in omitted:
        files = [file for file in base if owner.owns(file.name)]
        if not files:
            raise ToolError(f"Missing Main coverage for {owner.flag}")
        carried.extend(files)
    return carried


def evaluate(env: Mapping[str, str]) -> None:
    merge = tested_merge(env)
    configured = read_owners()
    selected = select(env["COVERAGE_OWNERS"], configured)
    omitted = [owner for owner in configured.values() if owner not in selected]
    settings = codecov.read_settings()
    changes = pr_sources(merge, settings.ignore)
    codecov.require_changed_owners(changes, selected)
    files = measurements(validated(Path(env["REPORTS_DIR"]), selected), settings.ignore)
    head = file_reports(files)
    base: Sequence[FileReport] = ()
    if omitted or needs_baseline(changes, head):
        if not env.get("BASELINE_DIR"):
            raise ToolError(f"Missing RWX Main coverage artifact for {merge.base_sha}")
        base = baseline(Path(env["BASELINE_DIR"]), merge.base_sha, list(configured.values()), settings.ignore)
    report_file_coverage(file_coverage(changes, head, base), len(changes))
    patch_coverage(merge, changes, files, settings.patch_target)
    totals = total(head + carryforward(base, omitted))
    print(f"RWX project: {totals.hits}/{totals.lines} lines, required {settings.project_target}")
    codecov.require_project(totals, settings.project_target)


if __name__ == "__main__":
    sys.exit(exit_status(lambda: evaluate(os.environ)))

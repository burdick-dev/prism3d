"""Query Codecov and GitHub for this attempt's uploads, the Main report or a pull request verdict.

An accepted upload is only queued. `uploads` waits for this attempt's reports before CI asks
Codecov to evaluate them, and `verdict` waits for the result before the pull request may merge.

    python3 -m tools.ci.coverage.codecov uploads
    python3 -m tools.ci.coverage.codecov ready
    python3 -m tools.ci.coverage.codecov verdict
"""

import json
import os
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from decimal import Decimal
from enum import Enum
from http.client import HTTPException
from pathlib import Path

from tools.ci.coverage.file_floors import (
    Change,
    FileReport,
    Totals,
    checked_totals,
    file_coverage,
    needs_baseline,
    pr_sources,
    report_file_coverage,
)
from tools.ci.coverage.owners import Owner, read_owners, select
from tools.ci.pr_merge import tested_merge
from tools.process import ToolError, exit_status, output

# Codecov posts patch results as either a check run or a commit status. Only accept the
# Codecov GitHub App and codecov[bot], not a namesake.
CODECOV_APP = 254
CODECOV_BOT = 22429695

POLL_SECONDS = 10.0
SERVICE_WAIT_SECONDS = 180.0
# The workspace PostgreSQL pass alone took 23 minutes in Main run 51690549611.
ACTIVE_BASE_WAIT_SECONDS = 30 * 60.0

Fetch = Callable[[str, str | None], object | None]
"""Read a URL as JSON, with an optional bearer token. None means not there yet, so ask again."""


@dataclass(frozen=True)
class Upload:
    """One report Codecov holds for a commit."""

    upload_type: str
    state: str
    flags: tuple[str, ...]
    name: str


@dataclass(frozen=True)
class Check:
    """A GitHub check run on the commit."""

    name: str
    app: int | None
    status: str
    conclusion: str | None
    completed_at: str | None


@dataclass(frozen=True)
class Status:
    """A GitHub commit status on the commit."""

    context: str
    creator: int | None
    state: str
    updated_at: str


@dataclass(frozen=True)
class Report:
    """Codecov's report for one commit. Files are absent when the report carries none."""

    commitid: str
    state: str
    totals: Totals | None
    files: tuple[FileReport, ...] | None = None


@dataclass(frozen=True)
class Settings:
    """What this check reads from codecov.yml."""

    ignore: tuple[str, ...]
    project_target: str
    patch_target: str = ""


class Outcome(Enum):
    """What Codecov has said about one of its statuses since the reports were merged."""

    ABSENT = "absent"
    PENDING = "pending"
    SUCCESS = "success"


class Stage(Enum):
    """The evidence still needed before coverage may proceed."""

    UPLOADS = "owner uploads"
    BASE_UPLOADS = "exact tested base owner uploads"
    MAIN_REPORT = "complete Main file report"
    VERDICT = "fresh Codecov patch/project verdict"
    HEAD_REPORT = "exact head report"
    BASE_REPORT = "exact tested base file report"


@dataclass(frozen=True)
class Pending:
    stage: Stage
    detail: str


class CodecovRejectedError(ToolError):
    """Codecov reported a result other than success for a status."""

    def __init__(self, name: str, result: str) -> None:
        super().__init__(f"{name}: {result}")
        self.name = name
        self.result = result


class ProjectBelowTargetError(ToolError):
    """The combined coverage on the head commit is below the project target."""

    def __init__(self, totals: Totals, target: str) -> None:
        super().__init__(f"Codecov project: {totals.hits}/{totals.lines} lines covered, below {target}")
        self.totals = totals
        self.target = target


class MissingFileReportError(ToolError):
    """A complete commit report has no per-file coverage."""

    def __init__(self, sha: str) -> None:
        super().__init__(f"Missing Codecov file report for {sha}")
        self.sha = sha


class TimedOutError(ToolError):
    """What was waited for did not happen in time. A missing answer is never a pass."""

    def __init__(self, context: str, pending: Pending | None, seconds: float) -> None:
        detail = f": {pending.stage.value} ({pending.detail})" if pending else ""
        if pending and pending.stage in (Stage.BASE_UPLOADS, Stage.BASE_REPORT):
            detail += (
                ". Check Main coverage for this exact base; recover its failed jobs first, "
                "then re-run failed PR jobs. Re-run all jobs if artifacts expired."
            )
        super().__init__(f"{context}: timed out after {seconds:g}s{detail}")
        self.pending = pending


def attempt_problem(uploads: Sequence[Upload], flags: Sequence[str], attempt: str) -> Pending | None:
    """Require exactly one merged upload per selected flag from this run attempt."""
    expected = {f"{attempt}-{flag}": (flag,) for flag in flags}
    current = [
        upload for upload in uploads if upload.upload_type == "uploaded" and upload.name.startswith(f"{attempt}-")
    ]
    merged = {upload.name: upload.flags for upload in current if upload.state == "merged"}
    if missing := sorted(flag[0] for name, flag in expected.items() if merged.get(name) != flag):
        return Pending(Stage.UPLOADS, f"missing, unmerged or misflagged: {', '.join(missing)}")
    if not expected or len(current) != len(expected):
        return Pending(Stage.UPLOADS, "empty selection or duplicate/unexpected uploads in this attempt")
    return None


def has_legacy_coverage(uploads: Sequence[Upload]) -> bool:
    """A merged language flag could mask a miss in the new disjoint owner reports."""
    return any(
        upload.state in ("merged", "complete") and {"rust", "web"}.intersection(upload.flags) for upload in uploads
    )


def seeded(uploads: Sequence[Upload], flags: Sequence[str]) -> bool:
    """A main baseline is one complete attempt with no overlapping legacy language uploads."""
    if has_legacy_coverage(uploads):
        return False
    attempts = {match[1] for upload in uploads if (match := re.match(r"^(\d+-\d+)-", upload.name))}
    return any(attempt_problem(uploads, flags, attempt) is None for attempt in attempts)


def _check_result(name: str, checks: Sequence[Check], since: str) -> str | None:
    check = next((item for item in checks if item.name == name and item.app == CODECOV_APP), None)
    if check is None:
        return None
    if check.status != "completed":
        return "pending"
    if check.completed_at and check.completed_at > since:
        return check.conclusion or "error"
    return None


def _commit_status(name: str, statuses: Sequence[Status], since: str) -> str | None:
    status = next((item for item in statuses if item.context == name and item.creator == CODECOV_BOT), None)
    if status is not None and status.updated_at > since:
        return status.state
    return None


def result_for(name: str, checks: Sequence[Check], statuses: Sequence[Status], since: str) -> Outcome:
    """Combine the check run and the commit status. A failing one is never masked by a success."""
    results = [_check_result(name, checks, since), _commit_status(name, statuses, since)]
    for result in results:
        if result and result not in ("success", "pending"):
            raise CodecovRejectedError(name, result)
    if "pending" in results:
        return Outcome.PENDING
    return Outcome.SUCCESS if "success" in results else Outcome.ABSENT


def verdict(checks: Sequence[Check], statuses: Sequence[Status], since: str) -> bool:
    """Patch must have passed since the merge. Project may be absent, but not pending or failing."""
    patch = result_for("codecov/patch", checks, statuses, since)
    project = result_for("codecov/project", checks, statuses, since)
    return patch is Outcome.SUCCESS and project is not Outcome.PENDING


def project_passed(report: Report, sha: str, target: str) -> bool:
    """Check the head's own completed totals against the project target, without rounding up.

    Codecov doesn't always publish a project status. Its commit report includes the combined
    coverage, including the carried-forward flag on a one-suite pull request.
    """
    if report.commitid != sha or report.state != "complete":
        return False
    require_project(checked_totals(report.totals, "project"), target)
    return True


def percentage(target: str) -> Decimal:
    """Compare integer line counts to the configured percentage without rounding."""
    if not re.fullmatch(r"\d+(\.\d+)?%", target):
        raise ToolError(f"Invalid coverage target: {target}")
    return Decimal(target[:-1])


def require_project(totals: Totals, target: str) -> None:
    if totals.hits * 100 < totals.lines * percentage(target):
        raise ProjectBelowTargetError(totals, target)


def report_files(report: Report, sha: str) -> tuple[FileReport, ...] | None:
    """Only use complete per-file evidence for the requested commit."""
    if report.commitid != sha or report.state != "complete":
        return None
    if not report.files:
        raise MissingFileReportError(sha)
    return report.files


def wait_for(
    context: str,
    probe: Callable[[], Pending | None],
    timeout: float = SERVICE_WAIT_SECONDS,
    *,
    clock: Callable[[], float] = time.monotonic,
    sleep: Callable[[float], None] = time.sleep,
) -> None:
    """Recheck the same evidence; log what is outstanding when it changes."""
    deadline = clock() + timeout
    previous = None
    while clock() < deadline:
        pending = probe()
        if pending is None:
            print(f"Verified {context}")
            return
        if pending != previous:
            print(f"{context}: waiting for {pending.stage.value} ({pending.detail})", flush=True)
        previous = pending
        sleep(min(POLL_SECONDS, max(0.0, deadline - clock())))
    raise TimedOutError(context, previous, timeout)


def _mapping(value: object) -> Mapping[str, object]:
    return value if isinstance(value, Mapping) else {}


def _items(value: object) -> list[object]:
    return list(value) if isinstance(value, list) else []


def _text(value: object) -> str:
    return value if isinstance(value, str) else ""


def _optional_text(value: object) -> str | None:
    return value if isinstance(value, str) else None


def _whole(value: object) -> int | None:
    if isinstance(value, bool):
        return None
    if isinstance(value, int):
        return value
    if isinstance(value, float) and value.is_integer():
        return int(value)
    return None


def _identifier(value: object) -> int | None:
    return _whole(_mapping(value).get("id"))


def parse_totals(value: object) -> Totals | None:
    """Read hit and line counts. Anything that is not two whole numbers is no totals at all."""
    fields = _mapping(value)
    hits, lines = _whole(fields.get("hits")), _whole(fields.get("lines"))
    return None if hits is None or lines is None else Totals(hits, lines)


def parse_uploads(value: object) -> list[Upload]:
    """Read the uploads Codecov lists for a commit."""
    uploads: list[Upload] = []
    for item in _items(_mapping(value).get("results")):
        fields = _mapping(item)
        flags = tuple(_text(flag) for flag in _items(fields.get("flags")))
        uploads.append(
            Upload(_text(fields.get("upload_type")), _text(fields.get("state")), flags, _text(fields.get("name")))
        )
    return uploads


def parse_checks(value: object) -> list[Check]:
    """Read GitHub's check runs for a commit."""
    checks: list[Check] = []
    for item in _items(_mapping(value).get("check_runs")):
        fields = _mapping(item)
        checks.append(
            Check(
                _text(fields.get("name")),
                _identifier(fields.get("app")),
                _text(fields.get("status")),
                _optional_text(fields.get("conclusion")),
                _optional_text(fields.get("completed_at")),
            )
        )
    return checks


def parse_statuses(value: object) -> list[Status]:
    """Read GitHub's commit statuses for a commit."""
    statuses: list[Status] = []
    for item in _items(value):
        fields = _mapping(item)
        statuses.append(
            Status(
                _text(fields.get("context")),
                _identifier(fields.get("creator")),
                _text(fields.get("state")),
                _text(fields.get("updated_at")),
            )
        )
    return statuses


def parse_report(value: object) -> Report:
    """Read Codecov's report for a commit, with its per-file totals when it has them."""
    fields = _mapping(value)
    listed = _mapping(fields.get("report")).get("files")
    files = None
    if isinstance(listed, list):
        files = tuple(
            FileReport(_text(_mapping(item).get("name")), parse_totals(_mapping(item).get("totals"))) for item in listed
        )
    return Report(_text(fields.get("commitid")), _text(fields.get("state")), parse_totals(fields.get("totals")), files)


def parse_settings(value: object) -> Settings:
    """Read ignore globs and both line targets from codecov.yml's parsed content."""
    fields = _mapping(value)
    status = _mapping(_mapping(fields.get("coverage")).get("status"))

    def target(name: str) -> str:
        return _text(_mapping(_mapping(status.get(name)).get("default")).get("target"))

    return Settings(
        tuple(_text(pattern) for pattern in _items(fields.get("ignore"))), target("project"), target("patch")
    )


def read_settings(path: Path = Path("codecov.yml")) -> Settings:
    """Read codecov.yml through yq, since the standard library has no YAML parser."""
    return parse_settings(json.loads(output(["yq", "-o=json", ".", path])))


def http_get(url: str, token: str | None = None) -> object | None:
    """Read JSON, retrying unavailable endpoints within the caller's evidence deadline."""
    headers = {"Authorization": f"Bearer {token}"} if token else {}
    try:
        with urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=10) as response:
            parsed: object = json.loads(response.read())
            return parsed
    except urllib.error.HTTPError as error:
        error.close()
        if error.code == 404:
            return None
        if error.code == 429 or error.code >= 500:
            print(f"{url}: temporarily unavailable (HTTP {error.code})")
            return None
        raise ToolError(f"{url}: HTTP {error.code}") from error
    except (urllib.error.URLError, ConnectionError, TimeoutError, HTTPException, ValueError) as error:
        # A response body or exception message could contain credentials.
        print(f"{url}: temporarily unavailable ({type(error).__name__})")
        return None


def commit_uploads(fetch: Fetch, commit: str) -> list[Upload] | None:
    """Read every upload on a commit, including old attempts and carried-forward flags."""
    page = 1
    uploads: list[Upload] = []
    while True:
        suffix = "" if page == 1 else f"&page={page}"
        data = fetch(f"{commit}uploads/?page_size=100{suffix}", None)
        if data is None:
            return None
        uploads.extend(parse_uploads(data))
        if not _mapping(data).get("next"):
            return uploads
        page += 1


def prior_run_flags(uploads: Sequence[Upload], attempt: str) -> set[str]:
    """Return measured flags from earlier attempts of this run on the same commit."""
    # Re-running all jobs keeps the same tested merge. A measured flag from an earlier attempt of
    # this run is also valid on this head; uploads from other runs are not.
    run_id, current_attempt = attempt.split("-")
    return {
        match[2]
        for upload in uploads
        if upload.upload_type == "uploaded"
        and upload.state == "merged"
        and (match := re.fullmatch(rf"{re.escape(run_id)}-(\d+)-(.+)", upload.name))
        and int(match[1]) < int(current_attempt)
        and upload.flags == (match[2],)
    }


def pending_uploads(
    fetch: Fetch, commit: str, flags: Sequence[str], attempt: str, carried: frozenset[str] = frozenset()
) -> Pending | None:
    """Require this attempt's uploads and coverage evidence for every omitted flag."""
    data = commit_uploads(fetch, commit)
    if data is None:
        return Pending(Stage.UPLOADS, "Codecov upload listing unavailable")
    if has_legacy_coverage(data):
        raise ToolError("Legacy Codecov rust/web uploads overlap owner flags on this head; use a fresh head SHA")
    if problem := attempt_problem(data, flags, attempt):
        return problem
    carried_flags = {
        upload.flags[0]
        for upload in data
        if upload.upload_type == "carriedforward" and upload.state == "complete" and len(upload.flags) == 1
    }
    if missing := sorted(carried - carried_flags - prior_run_flags(data, attempt)):
        return Pending(Stage.UPLOADS, f"missing carryforward evidence: {', '.join(missing)}")
    return None


def pending_baseline(fetch: Fetch, commits: str, base_sha: str, flags: Sequence[str]) -> Pending | None:
    """Allow carryforward only from a complete owner set on the tested first parent."""
    data = commit_uploads(fetch, f"{commits}/{base_sha}/")
    if data is None:
        return Pending(Stage.BASE_UPLOADS, f"{base_sha}: upload listing unavailable")
    if has_legacy_coverage(data):
        raise ToolError(f"Legacy Codecov rust/web flags on {base_sha}; update the PR against an owner-covered base")
    if not seeded(data, flags):
        return Pending(Stage.BASE_UPLOADS, f"{base_sha}: no single merged attempt for all {len(flags)} flags")
    return None


def commits_endpoint(repository: str) -> str:
    owner, _, repo = repository.partition("/")
    if not owner or not repo:
        raise ToolError("Missing Codecov repository")
    return f"https://api.codecov.io/api/v2/github/{owner}/repos/{repo}/commits"


def pending_main_report(fetch: Fetch, commits: str, sha: str) -> Pending | None:
    """After successful publication, observe file availability without sending another upload."""
    report = parse_report(fetch(f"{commits}/{sha}/", None))
    if report.commitid != sha or report.state != "complete" or not report.files:
        return Pending(Stage.MAIN_REPORT, f"{sha} unavailable or not complete; retry this read-only job")
    checked_totals(report.totals, sha)
    for file in report.files:
        if not file.name:
            raise MissingFileReportError(sha)
        checked_totals(file.totals, file.name)
    return None


def github_verdict(fetch: Fetch, github: str, token: str, since: str) -> bool:
    """Ask GitHub once for Codecov's check runs and statuses on the commit."""
    checks = fetch(f"{github}/check-runs?app_id={CODECOV_APP}&per_page=100", token)
    statuses = fetch(f"{github}/statuses?per_page=100", token)
    if checks is None or statuses is None:
        return False
    return verdict(parse_checks(checks), parse_statuses(statuses), since)


def pending_results(
    fetch: Fetch,
    *,
    commits: str,
    sha: str,
    base_sha: str,
    github: str,
    token: str,
    since: str,
    settings: Settings,
    changes: Sequence[Change],
    summary: Path | None = None,
) -> Pending | None:
    """Recheck patch, project and file floors together; any measured failure stops the wait."""
    if not github_verdict(fetch, github, token, since):
        return Pending(Stage.VERDICT, f"head {sha}, newer than {since}")
    data = fetch(f"{commits}/{sha}/", None)
    report = parse_report(data)
    if not project_passed(report, sha, settings.project_target):
        return Pending(Stage.HEAD_REPORT, f"{sha} unavailable or not complete")
    if not changes:
        return None
    head = report_files(report, sha) or ()
    base: Sequence[FileReport] = ()
    if needs_baseline(changes, head):
        baseline = parse_report(fetch(f"{commits}/{base_sha}/", None))
        files = report_files(baseline, base_sha)
        if files is None:
            state = "not complete" if baseline.commitid == base_sha else "unavailable"
            return Pending(Stage.BASE_REPORT, f"{base_sha} is {state}")
        base = files
    report_file_coverage(file_coverage(changes, head, base), len(changes), summary)
    return None


def active_main_run(fetch: Fetch, repository: str, base_sha: str) -> str | None:
    """Public Actions metadata can extend the wait, but is never coverage evidence."""
    query = urllib.parse.urlencode({"event": "push", "branch": "main", "head_sha": base_sha, "per_page": 10})
    actions = f"repos/{repository}/actions"
    endpoint = f"https://api.github.com/{actions}/workflows/main-coverage.yml/runs?{query}"
    try:
        data = fetch(endpoint, None)
    except ToolError as error:
        print(f"Could not look up Main coverage for {base_sha}: {error}")
        return None
    for value in _items(_mapping(data).get("workflow_runs")):
        run = _mapping(value)
        if (
            run.get("head_sha") == base_sha
            and run.get("head_branch") == "main"
            and run.get("event") == "push"
            and run.get("status") in ("queued", "requested", "pending", "waiting", "in_progress")
            and (run_id := _identifier(run))
        ):
            return f"https://github.com/{repository}/actions/runs/{run_id}"
    return None


def wait_for_results(
    context: str,
    probe: Callable[[], Pending | None],
    base_run: Callable[[], str | None],
    *,
    wait: Callable[[str, Callable[[], Pending | None], float], None] = wait_for,
) -> None:
    """Extend only a wait blocked on a known-running exact base, without uploading again."""
    try:
        wait(context, probe, SERVICE_WAIT_SECONDS)
        return
    except TimedOutError as error:
        if error.pending is None or error.pending.stage not in (Stage.BASE_UPLOADS, Stage.BASE_REPORT):
            raise
        if not (run := base_run()):
            raise
    print(f"{context}: allowing up to {ACTIVE_BASE_WAIT_SECONDS:g}s more for active Main coverage: {run}", flush=True)
    wait(context, probe, ACTIVE_BASE_WAIT_SECONDS)


def _attempt_id(env: Mapping[str, str]) -> str:
    run, run_attempt = env.get("GITHUB_RUN_ID", ""), env.get("GITHUB_RUN_ATTEMPT", "")
    if not run.isdigit() or not run_attempt.isdigit():
        raise ToolError("Missing Codecov run ID or attempt")
    return f"{run}-{run_attempt}"


def _wait_for_uploads(commit: str, env: Mapping[str, str], fetch: Fetch) -> None:
    configured = read_owners()
    flags = [owner.flag for owner in select(env.get("COVERAGE_OWNERS", ""), configured)]
    carried = frozenset(configured.keys() - set(flags))
    attempt = _attempt_id(env)
    wait_for(
        f"Codecov uploads for {env['HEAD_SHA']} (run {attempt}; {', '.join(flags)})",
        lambda: pending_uploads(fetch, commit, flags, attempt, carried),
    )


def guard_carryforward(commits: str, env: Mapping[str, str], fetch: Fetch) -> None:
    """Only untouched owners may carry forward, and only when the base has full coverage."""
    configured = read_owners()
    selected = select(env.get("COVERAGE_OWNERS", ""), configured)
    merge = tested_merge(env)
    print(
        f"Coverage checkout {merge.merge_sha}: head {env['HEAD_SHA']}, exact tested base {merge.base_sha}",
        flush=True,
    )
    require_changed_owners(pr_sources(merge, read_settings().ignore), selected)
    if len(selected) < len(configured):
        wait_for_baseline(commits, merge.base_sha, env["GITHUB_REPOSITORY"], list(configured), fetch)


def wait_for_baseline(commits: str, base: str, repository: str, flags: Sequence[str], fetch: Fetch) -> None:
    wait_for_results(
        f"Codecov carryforward from exact base {base}",
        lambda: pending_baseline(fetch, commits, base, flags),
        lambda: active_main_run(fetch, repository, base),
        wait=wait_for,
    )


def require_changed_owners(changes: Sequence[Change], selected: Sequence[Owner]) -> None:
    """An eligible changed file must be measured; carried-forward coverage cannot prove a new change."""
    missing = [change.path for change in changes if not any(owner.owns(change.path) for owner in selected)]
    if missing:
        raise ToolError(f"Changed sources outside the selected coverage owners: {', '.join(missing)}")


def _wait_for_verdict(commits: str, sha: str, env: Mapping[str, str], fetch: Fetch) -> None:
    token, since = env.get("GH_TOKEN"), env.get("SINCE")
    if not token or not since:
        raise ToolError("Missing Codecov verdict inputs")
    merge = tested_merge(env)
    repository = env["GITHUB_REPOSITORY"]
    github = f"https://api.github.com/repos/{repository}/commits/{sha}"
    settings = read_settings()
    changes = pr_sources(merge, settings.ignore)
    attempt = _attempt_id(env)
    context = f"Codecov results for {sha} (base {merge.base_sha}; run {attempt})"
    print(context, flush=True)
    wait_for_results(
        context,
        lambda: pending_results(
            fetch,
            commits=commits,
            sha=sha,
            base_sha=merge.base_sha,
            github=github,
            token=token,
            since=since,
            settings=settings,
            changes=changes,
        ),
        lambda: active_main_run(fetch, repository, merge.base_sha),
    )


def check(argv: Sequence[str], env: Mapping[str, str], fetch: Fetch = http_get) -> None:
    """Verify this run's evidence before and after publication."""
    commits = commits_endpoint(env.get("GITHUB_REPOSITORY", ""))
    sha = env.get("HEAD_SHA")
    if not sha:
        raise ToolError("Missing Codecov commit SHA")
    if argv[:1] == ["uploads"]:
        _wait_for_uploads(f"{commits}/{sha}/", env, fetch)
    elif argv[:1] == ["ready"]:
        wait_for(
            f"Codecov Main file report for {sha} (run {_attempt_id(env)})",
            lambda: pending_main_report(fetch, commits, sha),
            SERVICE_WAIT_SECONDS,
        )
    elif argv[:1] == ["verdict"]:
        _wait_for_verdict(commits, sha, env, fetch)
    elif argv[:1] == ["guard"]:
        guard_carryforward(commits, env, fetch)
    else:
        raise ToolError("Expected guard, uploads, ready, or verdict")


def main(argv: Sequence[str]) -> int:
    """Return the exit status for the command line."""
    return exit_status(lambda: check(list(argv), os.environ))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

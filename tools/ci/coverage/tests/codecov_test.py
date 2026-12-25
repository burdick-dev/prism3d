import os
import unittest
import urllib.error
from collections.abc import Callable, Sequence
from contextlib import redirect_stdout
from dataclasses import asdict, replace
from email.message import Message
from io import BytesIO
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import ClassVar
from unittest.mock import patch

from tools.ci.coverage.codecov import (
    Check,
    CodecovRejectedError,
    Fetch,
    MissingFileReportError,
    Outcome,
    Pending,
    ProjectBelowTargetError,
    Report,
    Settings,
    Stage,
    Status,
    TimedOutError,
    Upload,
    active_main_run,
    attempt_problem,
    check,
    http_get,
    parse_checks,
    parse_report,
    parse_settings,
    parse_statuses,
    parse_uploads,
    pending_baseline,
    pending_results,
    pending_uploads,
    project_passed,
    report_files,
    require_changed_owners,
    result_for,
    seeded,
    verdict,
    wait_for,
    wait_for_results,
)
from tools.ci.coverage.file_floors import Change, FileFailure, FileFloorsError, FileReport, InvalidTotalsError, Totals
from tools.ci.coverage.owners import read_owners
from tools.process import ToolError

RUST = Upload("uploaded", "merged", ("host-service",), "123-2-host-service")
WEB = Upload("uploaded", "merged", ("host-web",), "123-2-host-web")
FLAGS = ("host-service", "host-web")
LEGACY = Upload("uploaded", "merged", ("rust",), "121-1-rust")

SINCE = "2026-12-19T20:43:44Z"
LATER = "2026-12-19T20:44:47Z"
CHECK = Check("codecov/patch", 254, "completed", "success", LATER)
STATUS = Status("codecov/patch", 22429695, "success", LATER)

COMMITS = "https://codecov.invalid/commits"
GITHUB = "https://github.invalid/commits/head"
PATH = "host/web/src/view.ts"
SETTINGS = Settings((), "95%")


def quietly(task: object) -> object:
    """Call a function with its progress lines discarded."""
    assert callable(task)
    with Path(os.devnull).open("w", encoding="utf-8") as quiet, redirect_stdout(quiet):
        return task()


class Answers:
    """Stands in for Codecov and GitHub: answers each URL from a table and records what was asked."""

    def __init__(self, answers: dict[str, object | None]) -> None:
        self.answers = answers
        self.asked: list[tuple[str, str | None]] = []

    def __call__(self, url: str, token: str | None) -> object | None:
        self.asked.append((url, token))
        return self.answers.get(url)


def commit_report(sha: str, hits: int, files: list[tuple[str, int]] | None = None) -> dict[str, object]:
    listed = [{"name": name, "totals": {"hits": count, "lines": 100}} for name, count in files or []]
    return {"commitid": sha, "state": "complete", "totals": {"hits": hits, "lines": 10000}, "report": {"files": listed}}


def passing(head: dict[str, object], base: dict[str, object] | None = None) -> Answers:
    patch = {"name": "codecov/patch", "app": {"id": 254}, "status": "completed", "conclusion": "success"}
    return Answers(
        {
            f"{GITHUB}/check-runs?app_id=254&per_page=100": {"check_runs": [{**patch, "completed_at": LATER}]},
            f"{GITHUB}/statuses?per_page=100": [],
            f"{COMMITS}/head/": head,
            f"{COMMITS}/base/": base,
        }
    )


def results(fetch: Fetch, changes: list[Change], summary: Path | None = None) -> Pending | None:
    return pending_results(
        fetch,
        commits=COMMITS,
        sha="head",
        base_sha="base",
        github=GITHUB,
        token="token",
        since=SINCE,
        settings=SETTINGS,
        changes=changes,
        summary=summary,
    )


def ready(fetch: Answers, changes: list[Change], summary: Path | None = None) -> bool:
    return quietly(lambda: results(fetch, changes, summary)) is None


def uploads_ready(uploads: Sequence[Upload], flags: Sequence[str], attempt: str) -> bool:
    return attempt_problem(uploads, flags, attempt) is None


def uploads_merged(
    fetch: Fetch, commit: str, flags: Sequence[str], attempt: str, carried: frozenset[str] = frozenset()
) -> bool:
    return pending_uploads(fetch, commit, flags, attempt, carried) is None


class Uploads(unittest.TestCase):
    def test_every_selected_flag_must_be_merged_on_this_run_attempt_not_just_queued(self) -> None:
        self.assertTrue(uploads_ready([RUST, WEB], FLAGS, "123-2"))
        self.assertFalse(uploads_ready([RUST, replace(WEB, state="pending")], FLAGS, "123-2"))
        self.assertFalse(uploads_ready([RUST, replace(WEB, name="123-1-host-web")], FLAGS, "123-2"))
        self.assertFalse(uploads_ready([RUST, replace(WEB, upload_type="carriedforward")], FLAGS, "123-2"))
        self.assertFalse(uploads_ready([RUST, replace(WEB, flags=("host-service",))], FLAGS, "123-2"))
        self.assertTrue(uploads_ready([WEB, replace(RUST, name="123-1-host-service")], ["host-web"], "123-2"))

    def test_extra_duplicate_or_multiflagged_uploads_do_not_count(self) -> None:
        for uploads in (
            [RUST, WEB, replace(WEB, name="123-2-settings-web", flags=("settings-web",))],
            [RUST, WEB, WEB],
            [RUST, replace(WEB, flags=FLAGS)],
            [RUST, RUST],
        ):
            with self.subTest(uploads=uploads):
                self.assertFalse(uploads_ready(uploads, FLAGS, "123-2"))

    def test_no_selected_flag_is_never_ready(self) -> None:
        self.assertFalse(uploads_ready([], [], "123-2"))

    def test_codecov_is_asked_for_the_commits_uploads_and_an_unanswered_request_is_not_ready(self) -> None:
        url = f"{COMMITS}/head/uploads/?page_size=100"
        fetch = Answers({url: upload_page(WEB)})
        self.assertTrue(uploads_merged(fetch, f"{COMMITS}/head/", ["host-web"], "123-2"))
        self.assertEqual(fetch.asked, [(url, None)])
        self.assertFalse(uploads_merged(Answers({}), f"{COMMITS}/head/", ["host-web"], "123-2"))

    def test_an_extra_upload_on_a_later_page_still_blocks_finalizing(self) -> None:
        url = f"{COMMITS}/head/uploads/?page_size=100"
        fetch = Answers({url: upload_page(WEB, next_page=url + "&page=2"), url + "&page=2": upload_page(RUST)})
        self.assertFalse(uploads_merged(fetch, f"{COMMITS}/head/", ["host-web"], "123-2"))

    def test_each_unselected_flag_needs_actual_carryforward_evidence(self) -> None:
        url = f"{COMMITS}/head/uploads/?page_size=100"
        carried = replace(RUST, name="CF[1] - 121-1-host-service", upload_type="carriedforward", state="complete")
        for reports in (
            (WEB,),
            (WEB, replace(carried, state="pending")),
            (WEB, replace(RUST, name="122-1-host-service")),
        ):
            with self.subTest(reports=reports):
                self.assertFalse(
                    uploads_merged(
                        Answers({url: upload_page(*reports)}),
                        f"{COMMITS}/head/",
                        ["host-web"],
                        "123-2",
                        frozenset({"host-service"}),
                    )
                )
        self.assertTrue(
            uploads_merged(
                Answers({url: upload_page(WEB, carried, carried)}),
                f"{COMMITS}/head/",
                ["host-web"],
                "123-2",
                frozenset({"host-service"}),
            )
        )

    def test_a_legacy_upload_on_the_head_cannot_mask_owner_coverage(self) -> None:
        url = f"{COMMITS}/head/uploads/?page_size=100"
        for old in (LEGACY, replace(LEGACY, upload_type="carriedforward", state="complete")):
            with self.subTest(old=old), self.assertRaises(ToolError):
                uploads_merged(Answers({url: upload_page(WEB, old)}), f"{COMMITS}/head/", ["host-web"], "123-2")

    def test_full_to_partial_rerun_reuses_only_merged_omitted_flags_from_the_same_run(self) -> None:
        url = f"{COMMITS}/head/uploads/?page_size=100"
        previous = replace(RUST, name="123-1-host-service")
        for uploads, passes in (
            ((WEB, previous), True),
            ((WEB, replace(previous, state="pending")), False),
            ((WEB, replace(previous, name="124-1-host-service")), False),
            ((replace(WEB, name="123-1-host-web"), previous), False),
        ):
            with self.subTest(uploads=uploads):
                fetch = Answers({url: upload_page(*uploads)})
                self.assertEqual(
                    uploads_merged(fetch, f"{COMMITS}/head/", ["host-web"], "123-2", frozenset({"host-service"})),
                    passes,
                )

    def test_uploads_are_read_from_codecovs_answer(self) -> None:
        self.assertEqual(parse_uploads(upload_page(RUST)), [RUST])


def upload_page(*uploads: Upload, next_page: str | None = None) -> dict[str, object]:
    return {"results": [{**asdict(upload), "flags": list(upload.flags)} for upload in uploads], "next": next_page}


class Baseline(unittest.TestCase):
    def test_partial_prs_need_a_complete_attempt_without_legacy_overlap(self) -> None:
        self.assertTrue(seeded([RUST, WEB], FLAGS))
        self.assertTrue(seeded([RUST, WEB, replace(WEB, name="124-1-host-web")], FLAGS))
        self.assertFalse(seeded([RUST, replace(WEB, name="124-1-host-web")], FLAGS))
        self.assertFalse(seeded([RUST, WEB, LEGACY], FLAGS))
        self.assertFalse(seeded([LEGACY], FLAGS))
        self.assertFalse(seeded([RUST, replace(WEB, upload_type="carriedforward", state="complete")], FLAGS))

    def test_only_uploads_on_the_exact_base_allow_carryforward_publication(self) -> None:
        query = f"{COMMITS}/base/uploads/?page_size=100"
        lookup = Answers({query: upload_page(RUST, WEB)})
        self.assertIsNone(pending_baseline(lookup, COMMITS, "base", FLAGS))
        pending = pending_baseline(lookup, COMMITS, "other", FLAGS)
        self.assertEqual(pending and pending.stage, Stage.BASE_UPLOADS)
        self.assertEqual(lookup.asked, [(query, None), (f"{COMMITS}/other/uploads/?page_size=100", None)])

    def test_changed_production_cannot_carry_forward_from_an_unselected_owner(self) -> None:
        owners = read_owners()
        changes = [Change("apps/projects/web/src/view.ts", "apps/settings/web/src/old.ts")]
        with self.assertRaises(ToolError):
            require_changed_owners(changes, [owners["settings-web"]])
        require_changed_owners(changes, [owners["projects-web"]])


class Verdict(unittest.TestCase):
    def test_a_fresh_codecov_check_or_commit_status_is_accepted(self) -> None:
        self.assertTrue(verdict([CHECK], [], SINCE))
        self.assertTrue(verdict([], [STATUS], SINCE))

    def test_a_namesake_that_is_not_codecov_is_not_accepted(self) -> None:
        self.assertFalse(verdict([replace(CHECK, app=1)], [replace(STATUS, creator=1)], SINCE))
        self.assertFalse(verdict([replace(CHECK, app=None)], [replace(STATUS, creator=None)], SINCE))

    def test_a_result_from_before_the_reports_were_merged_is_not_accepted(self) -> None:
        self.assertFalse(verdict([], [replace(STATUS, updated_at="2026-12-19T20:00:00Z")], SINCE))
        self.assertFalse(verdict([replace(CHECK, completed_at=SINCE)], [replace(STATUS, updated_at=SINCE)], SINCE))

    def test_an_unfinished_result_is_not_accepted(self) -> None:
        self.assertFalse(verdict([replace(CHECK, status="in_progress", completed_at=None)], [], SINCE))
        self.assertFalse(verdict([], [replace(STATUS, state="pending")], SINCE))

    def test_a_pending_project_status_holds_a_passing_patch(self) -> None:
        project = replace(STATUS, context="codecov/project", state="pending")
        self.assertEqual(result_for("codecov/project", [], [project], SINCE), Outcome.PENDING)
        self.assertFalse(verdict([CHECK], [project], SINCE))
        self.assertEqual(result_for("codecov/project", [CHECK], [STATUS], SINCE), Outcome.ABSENT)

    def test_a_failing_result_is_not_masked_by_a_success(self) -> None:
        cases: list[tuple[list[Check], list[Status], str, str]] = [
            ([replace(CHECK, conclusion="failure")], [], "codecov/patch", "failure"),
            ([replace(CHECK, conclusion=None)], [], "codecov/patch", "error"),
            ([CHECK], [replace(STATUS, state="error")], "codecov/patch", "error"),
            ([CHECK], [replace(STATUS, context="codecov/project", state="failure")], "codecov/project", "failure"),
        ]
        for checks, statuses, name, result in cases:
            with self.subTest(name=name, result=result), self.assertRaises(CodecovRejectedError) as raised:
                verdict(checks, statuses, SINCE)
            self.assertEqual((raised.exception.name, raised.exception.result), (name, result))

    def test_checks_and_statuses_are_read_from_githubs_answers(self) -> None:
        run = {"name": "codecov/patch", "app": {"id": 254}, "status": "completed", "conclusion": "success"}
        self.assertEqual(parse_checks({"check_runs": [{**run, "completed_at": LATER}]}), [CHECK])
        self.assertEqual(
            parse_checks({"check_runs": [{"name": "build", "app": None, "status": "queued", "conclusion": None}]}),
            [Check("build", None, "queued", None, None)],
        )
        posted = {"context": "codecov/patch", "creator": {"id": 22429695}, "state": "success", "updated_at": LATER}
        self.assertEqual(parse_statuses([posted]), [STATUS])


class Project(unittest.TestCase):
    def test_the_exact_heads_completed_totals_meet_the_target_without_rounding_up(self) -> None:
        report = Report("head", "complete", Totals(9500, 10000))
        self.assertTrue(project_passed(report, "head", "95%"))
        with self.assertRaises(ProjectBelowTargetError) as raised:
            project_passed(replace(report, totals=Totals(9499, 10000)), "head", "95%")
        self.assertEqual((raised.exception.totals, raised.exception.target), (Totals(9499, 10000), "95%"))

    def test_a_fractional_target_is_compared_exactly(self) -> None:
        self.assertTrue(project_passed(Report("head", "complete", Totals(955, 1000)), "head", "95.5%"))
        with self.assertRaises(ProjectBelowTargetError):
            project_passed(Report("head", "complete", Totals(954, 1000)), "head", "95.5%")

    def test_another_commit_or_an_unfinished_report_is_not_a_result_yet(self) -> None:
        report = Report("head", "complete", Totals(9500, 10000))
        self.assertFalse(project_passed(report, "other", "95%"))
        self.assertFalse(project_passed(replace(report, state="pending"), "head", "95%"))

    def test_missing_or_impossible_totals_are_refused(self) -> None:
        for totals, missing in [(Totals(0, 0), False), (Totals(101, 100), False), (None, True)]:
            with self.subTest(totals=totals), self.assertRaises(InvalidTotalsError) as raised:
                project_passed(Report("head", "complete", totals), "head", "95%")
            self.assertEqual((raised.exception.label, raised.exception.missing), ("project", missing))

    def test_a_target_that_is_not_a_percentage_is_refused(self) -> None:
        with self.assertRaises(ToolError):
            project_passed(Report("head", "complete", Totals(9500, 10000)), "head", "auto")

    def test_the_target_and_ignore_globs_are_read_from_the_codecov_settings(self) -> None:
        parsed = {"coverage": {"status": {"project": {"default": {"target": "95%"}}}}, "ignore": ["e2e/**"]}
        self.assertEqual(parse_settings(parsed), Settings(("e2e/**",), "95%"))


class FileEvidence(unittest.TestCase):
    def test_only_complete_per_file_evidence_for_the_requested_commit_is_used(self) -> None:
        files = (FileReport(PATH, Totals(92, 100)),)
        report = Report("base", "complete", Totals(92, 100), files)
        self.assertEqual(report_files(report, "base"), files)
        self.assertIsNone(report_files(report, "head"))
        self.assertIsNone(report_files(replace(report, state="pending"), "base"))

    def test_a_complete_report_with_no_files_is_refused(self) -> None:
        for files in [(), None]:
            with self.subTest(files=files), self.assertRaises(MissingFileReportError) as raised:
                report_files(Report("base", "complete", Totals(92, 100), files), "base")
            self.assertEqual(raised.exception.sha, "base")

    def test_a_commit_report_is_read_from_codecovs_answer(self) -> None:
        self.assertEqual(
            parse_report(commit_report("head", 9500, [(PATH, 92)])),
            Report("head", "complete", Totals(9500, 10000), (FileReport(PATH, Totals(92, 100)),)),
        )
        self.assertEqual(
            parse_report({"commitid": "head", "state": "pending", "totals": None}),
            Report("head", "pending", None, None),
        )
        partial = {"commitid": "head", "state": "complete", "totals": {"hits": 1.5, "lines": 2}}
        self.assertEqual(parse_report(partial), Report("head", "complete", None, None))


class Results(unittest.TestCase):
    def test_a_pull_request_with_no_changed_sources_passes_on_patch_and_project_alone(self) -> None:
        fetch = passing(commit_report("head", 9500))
        self.assertTrue(ready(fetch, []))
        self.assertEqual(
            fetch.asked,
            [
                (f"{GITHUB}/check-runs?app_id=254&per_page=100", "token"),
                (f"{GITHUB}/statuses?per_page=100", "token"),
                (f"{COMMITS}/head/", None),
            ],
        )

    def test_an_unanswered_request_is_not_a_pass(self) -> None:
        for missing in [
            f"{GITHUB}/check-runs?app_id=254&per_page=100",
            f"{GITHUB}/statuses?per_page=100",
            f"{COMMITS}/head/",
        ]:
            with self.subTest(missing=missing):
                fetch = passing(commit_report("head", 9500))
                fetch.answers[missing] = None
                self.assertFalse(ready(fetch, []))

    def test_a_changed_file_at_its_floor_passes_without_reading_the_base_report(self) -> None:
        fetch = passing(commit_report("head", 9500, [(PATH, 95)]))
        self.assertTrue(ready(fetch, [Change(PATH, PATH)]))
        self.assertNotIn((f"{COMMITS}/base/", None), fetch.asked)

    def test_a_changed_file_below_ninety_five_percent_is_held_to_what_the_base_had(self) -> None:
        changes = [Change(PATH, PATH)]
        kept = passing(commit_report("head", 9500, [(PATH, 93)]), commit_report("base", 9500, [(PATH, 93)]))
        self.assertTrue(ready(kept, changes))
        dropped = passing(commit_report("head", 9500, [(PATH, 92)]), commit_report("base", 9500, [(PATH, 93)]))
        with TemporaryDirectory() as directory, self.assertRaises(FileFloorsError) as raised:
            ready(dropped, changes, Path(directory) / "summary")
        self.assertEqual(list(raised.exception.failures), [FileFailure(PATH, Totals(92, 100), Totals(93, 100))])

    def test_the_file_check_waits_for_a_base_report_that_is_not_complete(self) -> None:
        changes = [Change(PATH, PATH)]
        self.assertFalse(ready(passing(commit_report("head", 9500, [(PATH, 93)])), changes))
        pending = {**commit_report("base", 9500, [(PATH, 93)]), "state": "pending"}
        self.assertFalse(ready(passing(commit_report("head", 9500, [(PATH, 93)]), pending), changes))

    def test_changed_sources_with_no_file_report_on_the_head_are_refused(self) -> None:
        with self.assertRaises(MissingFileReportError):
            ready(passing(commit_report("head", 9500)), [Change(PATH)])

    def test_project_coverage_below_target_fails_even_when_patch_passed(self) -> None:
        with self.assertRaises(ProjectBelowTargetError):
            ready(passing(commit_report("head", 9499)), [])


class Waiting(unittest.TestCase):
    def test_a_missing_verdict_times_out_rather_than_passing(self) -> None:
        pending = Pending(Stage.VERDICT, "pending")
        clock = Clock()
        with self.assertRaises(TimedOutError) as raised:
            quietly(lambda: clock.wait("head", lambda: pending, 1))
        self.assertEqual(raised.exception.pending, pending)

    def test_it_asks_again_after_a_pause_until_the_time_is_up(self) -> None:
        now = [0.0]
        pauses: list[float] = []

        def sleep(seconds: float) -> None:
            pauses.append(seconds)
            now[0] += seconds

        with self.assertRaises(TimedOutError):
            quietly(
                lambda: wait_for(
                    "head", lambda: Pending(Stage.VERDICT, "pending"), 30, clock=lambda: now[0], sleep=sleep
                )
            )
        self.assertEqual(pauses, [10.0, 10.0, 10.0])

    def test_it_stops_asking_once_the_answer_is_yes(self) -> None:
        answers = iter([Pending(Stage.VERDICT, "pending"), None])
        pauses: list[float] = []
        quietly(lambda: wait_for("patch", lambda: next(answers), 30, clock=lambda: 0.0, sleep=pauses.append))
        self.assertEqual(pauses, [10.0])


class Clock:
    def __init__(self) -> None:
        self.now = 0.0

    def advance(self, seconds: float) -> None:
        self.now += seconds

    def wait(self, context: str, probe: Callable[[], Pending | None], timeout: float) -> None:
        wait_for(context, probe, timeout, clock=lambda: self.now, sleep=self.advance)


BASE_RUNS = (
    "https://api.github.com/repos/owner/repo/actions/workflows/main-coverage.yml/runs"
    "?event=push&branch=main&head_sha=base&per_page=10"
)
BASE_RUN = {"id": 321, "head_sha": "base", "head_branch": "main", "event": "push", "status": "in_progress"}
BASE_REPORT = f"{COMMITS}/base/"
PATCH_RUNS = f"{GITHUB}/check-runs?app_id=254&per_page=100"


class Recovery(unittest.TestCase):
    def wait_for_owners(self, fetch: Fetch, clock: Clock) -> None:
        quietly(
            lambda: wait_for_results(
                "owner baseline",
                lambda: pending_baseline(fetch, COMMITS, "base", FLAGS),
                lambda: active_main_run(fetch, "owner/repo", "base"),
                wait=clock.wait,
            )
        )

    def test_partial_upload_can_start_after_a_slow_main_finishes_one_complete_attempt(self) -> None:
        clock = Clock()
        query = f"{BASE_REPORT}uploads/?page_size=100"
        service = Answers({BASE_RUNS: {"workflow_runs": [BASE_RUN]}})

        def fetch(url: str, token: str | None) -> object | None:
            if clock.now >= 25 * 60:
                service.answers[query] = upload_page(RUST, WEB)
            elif clock.now >= 120:
                service.answers[query] = upload_page(RUST, replace(WEB, name="123-1-host-web"))
            return service(url, token)

        self.wait_for_owners(fetch, clock)
        self.assertEqual(clock.now, 1500)
        self.assertEqual(set(service.asked), {(query, None), (BASE_RUNS, None)})

    def test_incomplete_owner_evidence_expires_even_when_main_is_running(self) -> None:
        for run, timeout in (
            (BASE_RUN, 1980),
            ({**BASE_RUN, "head_sha": "older"}, 180),
            ({**BASE_RUN, "status": "completed"}, 180),
        ):
            clock = Clock()
            fetch = Answers(
                {BASE_RUNS: {"workflow_runs": [run]}, f"{BASE_REPORT}uploads/?page_size=100": upload_page(WEB)}
            )
            with self.subTest(run=run), self.assertRaises(TimedOutError) as raised:
                self.wait_for_owners(fetch, clock)
            self.assertEqual(raised.exception.pending and raised.exception.pending.stage, Stage.BASE_UPLOADS)
            self.assertEqual(clock.now, timeout)

    def wait_for_pr(self, fetch: Fetch, clock: Clock) -> None:
        quietly(
            lambda: wait_for_results(
                "head and tested base",
                lambda: results(fetch, [Change(PATH, PATH)]),
                lambda: active_main_run(fetch, "owner/repo", "base"),
                wait=clock.wait,
            )
        )

    def test_a_late_exact_base_report_can_clear_the_floor_without_new_uploads(self) -> None:
        clock = Clock()
        service = passing(commit_report("head", 9872, [(PATH, 93)]))
        service.answers[BASE_RUNS] = {"workflow_runs": [BASE_RUN]}

        def fetch(url: str, token: str | None) -> object | None:
            if clock.now >= 12 * 60:
                service.answers[BASE_REPORT] = commit_report("base", 9872, [(PATH, 93)])
            return service(url, token)

        self.wait_for_pr(fetch, clock)
        self.assertEqual(clock.now, 720)
        self.assertIn((BASE_RUNS, None), service.asked)
        self.assertEqual({url for url, _ in service.asked}, set(service.answers))

    def test_an_unrelated_or_completed_main_run_does_not_extend_the_wait(self) -> None:
        for run in ({**BASE_RUN, "head_sha": "nearby"}, {**BASE_RUN, "status": "completed"}):
            clock = Clock()
            fetch = passing(commit_report("head", 9872, [(PATH, 93)]))
            fetch.answers[BASE_RUNS] = {"workflow_runs": [run]}
            with self.subTest(run=run), self.assertRaises(TimedOutError) as raised:
                self.wait_for_pr(fetch, clock)
            self.assertEqual(raised.exception.pending and raised.exception.pending.stage, Stage.BASE_REPORT)
            self.assertEqual(clock.now, 180)

    def test_a_running_main_job_does_not_excuse_a_permanently_missing_base(self) -> None:
        clock = Clock()
        fetch = passing(commit_report("head", 9872, [(PATH, 93)]))
        fetch.answers[BASE_RUNS] = {"workflow_runs": [BASE_RUN]}
        with self.assertRaises(TimedOutError) as raised:
            self.wait_for_pr(fetch, clock)
        self.assertEqual(raised.exception.pending and raised.exception.pending.stage, Stage.BASE_REPORT)
        self.assertEqual(clock.now, 1980)

    def test_a_stale_patch_does_not_get_the_extended_wait_or_satisfy_verdict(self) -> None:
        clock = Clock()
        fetch = passing(commit_report("head", 9872, [(PATH, 93)]))
        fetch.answers[PATCH_RUNS] = {"check_runs": [{**asdict(CHECK), "app": {"id": 254}, "completed_at": SINCE}]}
        fetch.answers[BASE_RUNS] = {"workflow_runs": [BASE_RUN]}
        with self.assertRaises(TimedOutError) as raised:
            self.wait_for_pr(fetch, clock)
        self.assertEqual(raised.exception.pending and raised.exception.pending.stage, Stage.VERDICT)
        self.assertEqual(clock.now, 180)
        self.assertNotIn((BASE_RUNS, None), fetch.asked)

    def test_a_late_base_report_still_fails_a_measured_regression(self) -> None:
        clock = Clock()
        service = passing(commit_report("head", 9872, [(PATH, 92)]))
        service.answers[BASE_RUNS] = {"workflow_runs": [BASE_RUN]}

        def fetch(url: str, token: str | None) -> object | None:
            if clock.now >= 360:
                service.answers[BASE_REPORT] = commit_report("base", 9872, [(PATH, 93)])
            return service(url, token)

        with self.assertRaises(FileFloorsError) as raised:
            self.wait_for_pr(fetch, clock)
        self.assertEqual(raised.exception.failures, (FileFailure(PATH, Totals(92, 100), Totals(93, 100)),))
        self.assertEqual(clock.now, 360)


class EndpointRecovery(unittest.TestCase):
    def test_upload_verification_recovers_when_the_listing_endpoint_returns(self) -> None:
        clock = Clock()
        commit = f"{COMMITS}/head/"
        unavailable = urllib.error.HTTPError(commit, 502, "gateway", Message(), BytesIO())
        self.addCleanup(unavailable.close)
        with patch(
            "urllib.request.urlopen",
            side_effect=[
                unavailable,
                TimeoutError("fixture"),
                BytesIO(
                    b'{"results":[{"upload_type":"uploaded","state":"pending","flags":["host-web"],'
                    b'"name":"123-2-host-web"}]}'
                ),
                BytesIO(
                    b'{"results":[{"upload_type":"uploaded","state":"merged","flags":["host-web"],'
                    b'"name":"123-2-host-web"}]}'
                ),
            ],
        ):
            quietly(
                lambda: clock.wait("uploads", lambda: pending_uploads(http_get, commit, ["host-web"], "123-2"), 180)
            )
        self.assertEqual(clock.now, 30)

    def test_an_endpoint_refusing_authentication_is_not_treated_as_pending(self) -> None:
        clock = Clock()
        denied = urllib.error.HTTPError(PATCH_RUNS, 401, "denied", Message(), BytesIO())
        self.addCleanup(denied.close)
        with patch("urllib.request.urlopen", side_effect=denied), self.assertRaises(ToolError) as raised:
            clock.wait("head", lambda: results(http_get, []), 180)
        self.assertNotIsInstance(raised.exception, TimedOutError)
        self.assertEqual(clock.now, 0)


class CommandLine(unittest.TestCase):
    ENV: ClassVar[dict[str, str]] = {
        "GITHUB_REPOSITORY": "owner/repo",
        "HEAD_SHA": "head",
        "GITHUB_RUN_ID": "123",
        "GITHUB_RUN_ATTEMPT": "2",
    }

    def test_main_readiness_only_reads_the_exact_completed_file_report(self) -> None:
        url = "https://api.codecov.io/api/v2/github/owner/repos/repo/commits/head/"
        clock = Clock()
        replies = iter([None, commit_report("older", 9900, [(PATH, 99)]), commit_report("head", 9500, [(PATH, 94)])])

        def fetch(endpoint: str, token: str | None) -> object | None:
            self.assertEqual((endpoint, token), (url, None))
            return next(replies)

        with patch("tools.ci.coverage.codecov.wait_for", clock.wait):
            check(["ready"], self.ENV, fetch)
        self.assertEqual(clock.now, 20)

    def test_main_readiness_times_out_without_a_file_report(self) -> None:
        url = "https://api.codecov.io/api/v2/github/owner/repos/repo/commits/head/"
        clock = Clock()
        fetch = Answers({url: commit_report("head", 9500)})
        with patch("tools.ci.coverage.codecov.wait_for", clock.wait), self.assertRaises(TimedOutError) as raised:
            check(["ready"], self.ENV, fetch)
        self.assertEqual(raised.exception.pending and raised.exception.pending.stage, Stage.MAIN_REPORT)
        self.assertEqual(clock.now, 180)

    def test_main_readiness_rejects_malformed_file_evidence(self) -> None:
        url = "https://api.codecov.io/api/v2/github/owner/repos/repo/commits/head/"
        fetch = Answers({url: commit_report("head", 9500, [(PATH, 101)])})
        with self.assertRaises(InvalidTotalsError) as raised:
            check(["ready"], self.ENV, fetch)
        self.assertEqual(raised.exception.label, PATH)

    def test_uploads_asks_codecov_about_this_repositorys_commit_and_run_attempt(self) -> None:
        url = "https://api.codecov.io/api/v2/github/owner/repos/repo/commits/head/uploads/?page_size=100"
        other_flags = read_owners().keys() - {"host-web"}
        carried = [Upload("carriedforward", "complete", (flag,), f"CF[1] - 122-1-{flag}") for flag in other_flags]
        fetch = Answers({url: upload_page(WEB, *carried)})
        quietly(lambda: check(["uploads"], {**self.ENV, "COVERAGE_OWNERS": '["host-web"]'}, fetch))
        self.assertEqual(fetch.asked, [(url, None)])

    def test_a_missing_repository_commit_or_command_is_refused_without_asking_anyone(self) -> None:
        fetch = Answers({})
        for argv, env in [
            (["uploads"], {"HEAD_SHA": "head"}),
            (["uploads"], {"GITHUB_REPOSITORY": "owner/repo"}),
            (["uploads"], {"GITHUB_REPOSITORY": "owner", "HEAD_SHA": "head"}),
            ([], self.ENV),
            (["other"], self.ENV),
            (["verdict"], self.ENV),
        ]:
            with self.subTest(argv=argv, env=env), self.assertRaises(ToolError):
                check(argv, env, fetch)
        self.assertEqual(fetch.asked, [])


if __name__ == "__main__":
    unittest.main()

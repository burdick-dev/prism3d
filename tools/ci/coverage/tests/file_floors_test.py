import json
import os
import subprocess
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.ci.coverage.codecov import parse_settings
from tools.ci.coverage.file_floors import (
    FLOOR,
    TARGET,
    Change,
    FileFailure,
    FileFloorsError,
    FileReport,
    InvalidTotalsError,
    Totals,
    changed_sources,
    file_coverage,
    glob_pattern,
    needs_baseline,
    pr_sources,
    report_file_coverage,
)
from tools.ci.pr_merge import MergeComparison
from tools.process import ROOT, output

CODECOV = json.loads(output(["yq", "-o=json", ".", ROOT / "codecov.yml"]))
IGNORE = parse_settings(CODECOV).ignore
PATH = "crates/prism3d/src/pages.rs"
WEB = "host/web/src/new screen.tsx"
ADDED = Change(PATH)
MODIFIED = Change(PATH, PATH)


def file(hits: int, lines: int = 100, name: str = PATH) -> FileReport:
    return FileReport(name, Totals(hits, lines))


class FileFloors(unittest.TestCase):
    def test_a_new_file_cannot_borrow_coverage_from_another_file_or_an_unrelated_base_path(self) -> None:
        head = [file(94), file(100, 100, WEB)]
        failures = file_coverage([ADDED, Change(WEB)], head, [file(90)])
        self.assertEqual(failures, [FileFailure(PATH, Totals(94, 100), TARGET)])
        self.assertEqual(file_coverage([ADDED], [file(95)], []), [])

    def test_a_modified_file_keeps_what_it_had_between_ninety_and_ninety_five_percent(self) -> None:
        cases = [
            (50, 89, FLOOR),
            (50, 90, None),
            (90, 90, None),
            (93, 92, Totals(93, 100)),
            (93, 93, None),
            (93, 94, None),
            (95, 94, TARGET),
            (99, 95, None),
        ]
        for before, after, required in cases:
            with self.subTest(before=before, after=after):
                expected = [] if required is None else [FileFailure(PATH, Totals(after, 100), required)]
                self.assertEqual(file_coverage([MODIFIED], [file(after)], [file(before)]), expected)

    def test_ratios_are_compared_exactly_even_when_the_displayed_percentages_match(self) -> None:
        below_prior = file_coverage([MODIFIED], [file(92999, 100000)], [file(93)])
        self.assertEqual(below_prior, [FileFailure(PATH, Totals(92999, 100000), Totals(93, 100))])
        self.assertEqual(file_coverage([MODIFIED], [file(23, 25)], [file(92)]), [])
        self.assertEqual(
            file_coverage([ADDED], [file(94999, 100000)], []), [FileFailure(PATH, Totals(94999, 100000), TARGET)]
        )

    def test_missing_head_evidence_fails_each_changed_file(self) -> None:
        self.assertEqual(file_coverage([ADDED, Change(WEB)], [], []), [FileFailure(PATH), FileFailure(WEB)])
        self.assertEqual(file_coverage([ADDED], [FileReport(PATH, None)], []), [FileFailure(PATH)])

    def test_a_file_with_no_history_requires_ninety_five_percent(self) -> None:
        self.assertEqual(file_coverage([MODIFIED], [file(94)], []), [FileFailure(PATH, Totals(94, 100), TARGET)])

    def test_an_untouched_file_below_the_floor_is_not_gated(self) -> None:
        self.assertEqual(file_coverage([MODIFIED], [file(95), file(1, 100, WEB)], []), [])

    def test_impossible_totals_are_refused_rather_than_compared(self) -> None:
        with self.assertRaises(InvalidTotalsError) as empty:
            file_coverage([ADDED], [file(0, 0)], [])
        self.assertEqual((empty.exception.label, empty.exception.missing), (PATH, False))
        with self.assertRaises(InvalidTotalsError) as over:
            file_coverage([MODIFIED], [file(91)], [file(120)])
        self.assertEqual((over.exception.label, over.exception.missing), (PATH, False))

    def test_only_a_modified_file_below_ninety_five_percent_needs_the_base_report(self) -> None:
        self.assertFalse(needs_baseline([ADDED], [file(94)]))
        self.assertFalse(needs_baseline([MODIFIED], [file(95), file(60, 100, WEB)]))
        self.assertTrue(needs_baseline([MODIFIED], [file(94)]))

    def test_every_failure_reaches_the_job_summary_before_the_gate_fails(self) -> None:
        failures = file_coverage([MODIFIED, Change(WEB)], [file(91)], [file(93)])
        expected = [FileFailure(PATH, Totals(91, 100), Totals(93, 100)), FileFailure(WEB)]
        self.assertEqual(failures, expected)
        with TemporaryDirectory() as directory:
            summary = Path(directory) / "summary"
            with self.assertRaises(FileFloorsError) as raised:
                report_file_coverage(failures, 2, summary)
            self.assertEqual((list(raised.exception.failures), raised.exception.count), (expected, 2))
            # The summary is what a person reads in GitHub, so its exact text is the contract.
            self.assertEqual(
                summary.read_text(encoding="utf-8"),
                "### Whole-file coverage: 2 of 2 changed source files failed\n\n"
                f"    {PATH}: 91% (91/100), requires 93% (93/100)\n"
                f"    {WEB}: missing Codecov file coverage\n",
            )

    def test_a_passing_check_writes_its_summary_and_does_not_fail(self) -> None:
        with TemporaryDirectory() as directory:
            summary = Path(directory) / "summary"
            with Path(os.devnull).open("w", encoding="utf-8") as quiet, redirect_stdout(quiet):
                report_file_coverage([], 3, summary)
            self.assertEqual(
                summary.read_text(encoding="utf-8"),
                "### Whole-file coverage: 0 of 3 changed source files failed\n\n\n",
            )

    def test_a_rename_uses_the_old_path_but_a_move_from_outside_production_code_is_new(self) -> None:
        old = "web/src/workshop-release.ts"
        host = "host/service/src/pages.rs"
        changes = changed_sources(f"R085\0{old}\0{WEB}\0R069\0{PATH}\0{host}\0R100\0tools/foo.rs\0{PATH}\0", IGNORE)
        self.assertEqual(changes, [Change(WEB, old), Change(host, PATH), ADDED])
        self.assertEqual(
            file_coverage(
                changes, [file(94, 100, WEB), file(94, 100, host), file(100)], [file(93, 100, old), file(93)]
            ),
            [],
        )

    def test_an_added_file_has_no_previous_path(self) -> None:
        self.assertEqual(changed_sources(f"A\0{PATH}\0M\0{WEB}\0", IGNORE), [ADDED, Change(WEB, WEB)])

    def test_a_rust_move_to_a_service_preserves_its_whole_file_gate(self) -> None:
        for new in (
            "apps/printers/service/src/camera_preferences/store.rs",
            "apps/projects/service/src/library/artifacts.rs",
            "storage/service/src/lib.rs",
        ):
            with self.subTest(path=new):
                changes = changed_sources(f"R100\0{PATH}\0{new}\0", IGNORE)
                self.assertEqual(changes, [Change(new, PATH)])
                self.assertEqual(file_coverage(changes, [file(94, name=new)], [file(93)]), [])

    def test_the_codecov_rust_flag_keeps_service_sources_not_web_sources(self) -> None:
        paths = [path if "*" in path else f"{path}**" for path in CODECOV["flags"]["rust"]["paths"]]
        flagged = [glob_pattern(path) for path in paths]
        for path in (
            "apps/printers/service/src/display_preference/store.rs",
            "apps/projects/service/src/lib.rs",
            "apps/projects/service/src/library/artifacts.rs",
            "storage/service/src/lib.rs",
        ):
            self.assertTrue(any(pattern.fullmatch(path) for pattern in flagged))
        self.assertFalse(any(pattern.fullmatch("apps/printers/web/src/record.ts") for pattern in flagged))

    def test_app_host_and_shared_sources_are_production(self) -> None:
        paths = [
            "apps/filament/web/src/elements/spool/spool.ts",
            "host/web/src/session.ts",
            "shared/web/src/config.ts",
        ]
        diff = "".join(f"A\0{name}\0" for name in paths)
        self.assertEqual(changed_sources(diff, IGNORE), [Change(name) for name in paths])

    def test_the_codecov_web_flag_keeps_nested_app_sources_and_not_an_app_service(self) -> None:
        # Codecov reads a path without a wildcard as a prefix, and one with a wildcard against the whole path.
        paths = [path if "*" in path else f"{path}**" for path in CODECOV["flags"]["web"]["paths"]]
        flagged = [glob_pattern(path) for path in paths]

        def kept(path: str) -> bool:
            return any(pattern.fullmatch(path) for pattern in flagged)

        self.assertTrue(kept("apps/filament/web/src/elements/spool/spool.ts"))
        self.assertTrue(kept("host/web/src/workshop-release.ts"))
        self.assertFalse(kept("web/src/workshop-release.ts"))
        self.assertFalse(kept("apps/filament/service/src/lib.rs"))

    def test_tests_declarations_entry_points_other_files_and_codecov_ignores_are_not_production(self) -> None:
        skipped = [
            "crates/filament/tests/inventory.rs",
            "crates/prism3d/src/feature/tests.rs",
            "crates/prism3d/src/feature_tests.rs",
            "crates/prism3d/src/feature/tests/fixtures.rs",
            "host/service/tests/pages.rs",
            "host/service/src/pages/tests.rs",
            "storage/service/tests/filesystem.rs",
            "apps/printers/service/tests/preferences.rs",
            "apps/printers/service/src/preferences/tests.rs",
            "apps/projects/service/tests/library/artifacts/protected_input.rs",
            "host/web/src/__tests__/helpers.ts",
            "host/web/src/feature.test.ts",
            "host/web/workshop/__tests__/release-fixture.ts",
            "host/web/workshop/entry.ts",
            "host/web/src/vite-env.d.ts",
            "host/web/src/layout.css",
            "apps/filament/web/src/elements/spool/__tests__/spool.test.ts",
            "apps/filament/web/vite.config.ts",
            "host/web/src/main.ts",
            "shared/web/src/sample-api.d.ts",
            "e2e/workshop.spec.ts",
            "scripts/codecov.ts",
        ]
        for name in skipped:
            with self.subTest(name=name):
                self.assertEqual(changed_sources(f"M\0{name}\0", IGNORE), [])
        self.assertEqual(changed_sources(f"M\0{PATH}\0", [*IGNORE, "crates/prism3d/src/**"]), [])
        self.assertEqual(changed_sources(f"M\0{PATH}\0", IGNORE), [MODIFIED])

    def test_real_git_rename_records_are_read_and_deletions_are_left_out(self) -> None:
        with TemporaryDirectory() as directory:
            root = Path(directory)

            def git(*args: str) -> None:
                subprocess.run(["git", *args], cwd=root, check=True, capture_output=True)

            git("init", "-q")
            git("config", "user.name", "Test")
            git("config", "user.email", "test@example.com")
            old = "host/web/src/old.tsx"
            (root / "host/web/src").mkdir(parents=True)
            (root / old).write_text("export const example = 42;", encoding="utf-8")
            (root / "host/web/src/deleted.ts").write_text("discard", encoding="utf-8")
            git("add", ".")
            git("commit", "--no-gpg-sign", "-qm", "base")
            (root / old).rename(root / WEB)
            git("rm", "-q", "host/web/src/deleted.ts")
            git("add", ".")
            git("commit", "--no-gpg-sign", "-qm", "move")
            self.assertEqual(pr_sources(MergeComparison("HEAD^", "HEAD"), IGNORE, root), [Change(WEB, old)])


if __name__ == "__main__":
    unittest.main()

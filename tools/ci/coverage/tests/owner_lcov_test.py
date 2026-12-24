import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.ci.coverage.owners import Owner, parse_owners, select
from tools.ci.coverage.reports import build_reports
from tools.ci.coverage.tests.reports_test import lcov
from tools.ci.coverage.web_lcov import Record, parse_lcov
from tools.process import ToolError

PRINTERS = Owner("printers-service", ("apps/printers/service/src/",))
HOST = Owner("host-service", ("crates/prism3d/", "host/service/"))
PROJECTS = Owner("projects-web", ("apps/projects/web/src/",))
PRODUCTION = Owner("production-web", ("apps/production/web/src/",))


class OwnerLcov(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.rust, self.release, self.elements = (self.root / name for name in ("rust", "release", "elements"))

    def test_rust_report_keeps_the_existing_counters_and_normalizes_runner_paths(self) -> None:
        host_path = "crates/prism3d/src/server.rs"
        rust_path = "apps/printers/service/src/lib.rs"
        rust_report = lcov(rust_path).replace("DA:1,1", "BRDA:1,0,0,1\nDA:1,1")
        self.rust.write_text(lcov("/code/work/" + host_path) + rust_report + lcov("/usr/root/external.rs"))
        reports = build_reports([PRINTERS, HOST], self.rust, [], repo=self.root, workspace=Path("/code/work"))
        self.assertEqual(reports, {PRINTERS: rust_report, HOST: lcov(host_path)})

    def test_bun_coverage_is_merged_before_zero_filling_only_the_selected_sources(self) -> None:
        source = "apps/projects/web/src/view.ts"
        missing = "apps/projects/web/src/components/unused.ts"
        production = "apps/production/web/src/view.ts"
        for filename in (missing, production, "apps/projects/web/src/components/__tests__/fixture.ts"):
            file = self.root / filename
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text("export const sample = 1;\n")
        self.release.write_text(lcov(source, 1) + lcov(production, 5))
        self.elements.write_text(lcov(source, 2))
        reports = build_reports([PROJECTS], None, [self.release, self.elements], repo=self.root, workspace=self.root)
        self.assertEqual(
            {owner: parse_lcov(report) for owner, report in reports.items()},
            {PROJECTS: [Record(source, ((1, 3),)), Record(missing, ((1, 0),))]},
        )

    def test_an_empty_bun_input_only_works_when_explicitly_allowed_and_has_real_source_to_zero_fill(self) -> None:
        production = "apps/production/web/src/view.ts"
        file = self.root / production
        file.parent.mkdir(parents=True)
        file.write_text("export const sample = 1;\n")
        self.elements.write_text("TN:\n")
        with self.assertRaises(ToolError):
            build_reports([PRODUCTION], None, [self.elements], repo=self.root, workspace=self.root)
        result = build_reports(
            [PRODUCTION],
            None,
            [self.elements],
            repo=self.root,
            workspace=self.root,
            allow_empty_web=frozenset({self.elements}),
        )
        self.assertEqual(parse_lcov(result[PRODUCTION]), [Record(production, ((1, 0),))])
        file.unlink()
        with self.assertRaises(ToolError):
            build_reports(
                [PRODUCTION],
                None,
                [self.elements],
                repo=self.root,
                workspace=self.root,
                allow_empty_web=frozenset({self.elements}),
            )

    def test_an_owner_missing_from_a_merged_llvm_report_cannot_publish(self) -> None:
        self.rust.write_text(lcov("apps/printers/service/src/lib.rs"))
        with self.assertRaises(ToolError):
            build_reports([PRINTERS, HOST], self.rust, [], repo=self.root, workspace=self.root)


class Configuration(unittest.TestCase):
    def test_overlapping_ownership_is_refused(self) -> None:
        with self.assertRaises(ToolError):
            parse_owners(
                {
                    "host-service": {"paths": ["crates/prism3d/"], "carryforward": True},
                    "printers-service": {"paths": ["crates/prism3d/src/prusa/"], "carryforward": True},
                }
            )

    def test_unknown_duplicate_or_missing_selection_is_refused(self) -> None:
        owners = {PROJECTS.flag: PROJECTS, HOST.flag: HOST}
        self.assertEqual(select("all", owners), [PROJECTS, HOST])
        self.assertEqual(select('["host-service"]', owners), [HOST])
        for selection in ("", "{}", "[]", "[17]", '["web"]', '["host-service","host-service"]'):
            with self.subTest(selection=selection), self.assertRaises(ToolError):
                select(selection, owners)

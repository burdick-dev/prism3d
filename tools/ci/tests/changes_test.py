import unittest

from tools.ci.changes import Selection, select


class Changes(unittest.TestCase):
    def test_a_run_with_no_base_selects_both_suites(self) -> None:
        self.assertEqual(select(None), Selection(rust=True, web=True))

    def test_an_empty_diff_selects_both_suites(self) -> None:
        self.assertEqual(select([]), Selection(rust=True, web=True))
        self.assertEqual(select([""]), Selection(rust=True, web=True))

    def test_documentation_alone_selects_neither_suite(self) -> None:
        paths = [
            "README.md",
            "AGENTS.md",
            "docs/development/ci.md",
            "docs/adr/0005-testing-trophy.md",
            ".github/ISSUE_TEMPLATE/bug.yml",
            ".github/CODEOWNERS",
            "crates/filament-service/migrations/README.md",
        ]
        self.assertEqual(select(paths), Selection(rust=False, web=False))

    def test_a_web_change_selects_web_and_not_rust(self) -> None:
        self.assertEqual(select(["web/src/workshop/card.tsx", "docs/README.md"]), Selection(rust=False, web=True))

    def test_each_web_layout_its_build_settings_and_its_tooling_select_web_and_not_rust(self) -> None:
        for path in (
            "apps/sample/web/src/record.ts",
            "host/web/src/main.ts",
            "shared/web/src/config.ts",
            "bun.lock",
            "package.json",
            "biome.json",
            "e2e/bare-host.browser.ts",
            "tools/ci/coverage/web_lcov.py",
            "tools/ci/lit_build.py",
            "tools/ci/lit_publications.py",
        ):
            with self.subTest(path=path):
                self.assertEqual(select([path]), Selection(rust=False, web=True))

    def test_a_shared_crate_beside_the_shared_web_sources_selects_rust(self) -> None:
        self.assertEqual(select(["shared/contracts/src/lib.rs"]), Selection(rust=True, web=False))

    def test_a_workflow_the_coverage_action_or_codecov_settings_selects_both(self) -> None:
        for path in (".github/workflows/repo.yml", ".github/actions/publish-coverage/action.yml", "codecov.yml"):
            with self.subTest(path=path):
                self.assertEqual(select([path]), Selection(rust=True, web=True))

    def test_any_other_file_selects_rust(self) -> None:
        for path in (
            "crates/prism3d/src/app.rs",
            "apps/printers/service/src/profile_preferences.rs",
            "Cargo.lock",
            "tools/ci/gate.py",
            "Dockerfile",
            "e2e/run.sh",
        ):
            with self.subTest(path=path):
                self.assertEqual(select([path]), Selection(rust=True, web=False))

    def test_another_composite_action_is_not_treated_as_the_coverage_action(self) -> None:
        self.assertEqual(select([".github/actions/setup-rust-coverage/action.yml"]), Selection(rust=True, web=False))

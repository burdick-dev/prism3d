import io
import json
import unittest
from contextlib import redirect_stderr
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci.ratchet import limit, main, measure_clippy, measure_source, tracked_sources
from tools.ci.rust_owners import LINT_PACKAGES
from tools.process import ROOT, run


def diagnostic(rule: str, path: str, line: int, column: int = 5, primary: bool = True) -> str:
    """Build one Cargo JSON message for a lint at a source position."""
    span = {"file_name": path, "line_start": line, "column_start": column, "is_primary": primary}
    return json.dumps({"reason": "compiler-message", "message": {"code": {"code": rule}, "spans": [span]}})


class Lines(unittest.TestCase):
    def test_each_kind_of_source_has_its_own_limit(self) -> None:
        self.assertEqual(limit("lines", "apps/printers/service/src/printers/store.rs"), 400)
        self.assertEqual(limit("lines", "shared/home-assistant/src/client.rs"), 400)
        self.assertEqual(limit("lines", "host/web/src/workshop-release.ts"), 250)
        self.assertEqual(limit("lines", "shared/web/foundation-tokens.css"), 300)
        self.assertEqual(limit("lines", "site/src/docs.ts"), 250)

    def test_tests_are_exempt_from_the_length_limit(self) -> None:
        long = "line\n" * 900
        self.assertEqual(
            measure_source(
                [
                    ("apps/filament/service/src/public_api/tests.rs", long),
                    ("apps/filament/service/tests/inventory/main.rs", long),
                    ("host/web/workshop/__tests__/card.test.ts", long),
                ]
            ),
            {},
        )

    def test_a_source_file_is_measured_by_its_line_count(self) -> None:
        self.assertEqual(
            measure_source([("crates/prism3d/src/app.rs", "line\n" * 401)]),
            {("lines", "crates/prism3d/src/app.rs"): 401},
        )

    def test_tracked_service_sources_are_measured_with_the_rust_limit(self) -> None:
        sources = [
            Path("host/service/src/lib.rs"),
            Path("observations/service/src/lib.rs"),
            Path("apps/printers/service/src/preferences/store.rs"),
            Path("storage/service/src/lib.rs"),
        ]
        with TemporaryDirectory() as directory:
            root = Path(directory)
            run(["git", "init", "-q"], cwd=root)
            for source in sources:
                (root / source).parent.mkdir(parents=True)
                (root / source).write_text("// line\n" * 401)
                run(["git", "add", source], cwd=root)
                self.assertEqual(limit("lines", source.as_posix()), 400)
            with patch("tools.ci.ratchet.ROOT", root):
                self.assertEqual(
                    measure_source(tracked_sources()), {("lines", source.as_posix()): 401 for source in sources}
                )

    def test_an_element_source_in_an_app_the_host_or_the_shared_library_is_limited_like_the_web_app(self) -> None:
        for path in ("apps/filament/web/src/spool-resource.ts", "host/web/src/session.ts", "shared/web/src/config.ts"):
            with self.subTest(path=path):
                self.assertEqual(measure_source([(path, "// line\n" * 251)]), {("lines", path): 251})
                self.assertEqual(limit("lines", path), 250)
        self.assertEqual(limit("lines", "apps/filament/web/src/elements/spool/__tests__/spool.test.ts"), 0)

    def test_a_last_line_without_a_newline_is_counted(self) -> None:
        self.assertEqual(
            measure_source([("crates/prism3d/src/app.rs", "line\n" * 400 + "line")]),
            {("lines", "crates/prism3d/src/app.rs"): 401},
        )


class TextAssertions(unittest.TestCase):
    def test_a_rust_assertion_that_searches_a_string_is_counted(self) -> None:
        source = (
            'assert!(error.contains("client_id"), "{error}");\n'
            'assert!(!offer.starts_with("v=1"));\n'
            "assert!(history.to_string().contains(&pending.id.to_string()));\n"
        )
        self.assertEqual(
            measure_source([("crates/identity/src/sign_in/provider.rs", source)]),
            {
                ("text-assert", "crates/identity/src/sign_in/provider.rs"): 3,
                ("lines", "crates/identity/src/sign_in/provider.rs"): 3,
            },
        )

    def test_membership_of_a_typed_value_and_production_string_handling_are_not_counted(self) -> None:
        source = 'assert!(ids.contains(&spool.id));\nif name.starts_with("ams") { return; }\nassert_eq!(grams, 750);\n'
        self.assertEqual(
            measure_source([("crates/filament/src/weight.rs", source)]),
            {("lines", "crates/filament/src/weight.rs"): 3},
        )

    def test_a_search_on_a_continuation_line_is_counted_in_an_inline_test_module(self) -> None:
        source = (
            'fn kind(name: &str) -> bool {\n    name.starts_with("ams")\n}\n'
            '#[cfg(test)]\nmod tests {\n    assert!(\n        body.contains("no_model"),\n    );\n}\n'
        )
        self.assertEqual(
            measure_source([("crates/filament/src/weight.rs", source)]),
            {("text-assert", "crates/filament/src/weight.rs"): 1, ("lines", "crates/filament/src/weight.rs"): 9},
        )

    def test_a_search_on_a_continuation_line_is_counted_in_a_test_file(self) -> None:
        source = 'assert!(\n    body.contains("no_model"),\n);\n'
        self.assertEqual(
            measure_source([("crates/prism3d/tests/ai_providers.rs", source)]),
            {("text-assert", "crates/prism3d/tests/ai_providers.rs"): 1},
        )

    def test_a_web_assertion_on_wording_is_counted(self) -> None:
        source = (
            'expect(alert.textContent).toContain("could not be reached");\n'
            "expect(label).toMatch(/Backup/);\n"
            'await expect(page.getByRole("alert")).toContainText("expired");\n'
            'await expect(heading).toHaveText("My Spools");\n'
        )
        self.assertEqual(
            measure_source([("host/web/workshop/__tests__/camera.test.ts", source), ("e2e/workshop.spec.ts", source)]),
            {
                ("text-assert", "host/web/workshop/__tests__/camera.test.ts"): 4,
                ("text-assert", "e2e/workshop.spec.ts"): 4,
            },
        )

    def test_membership_in_a_collection_of_values_is_not_counted(self) -> None:
        source = "expect(codes).toContain(spool.code);\nexpect(states).toEqual([ready]);\n"
        self.assertEqual(
            measure_source([("apps/filament/web/src/elements/my-spools/__tests__/list.test.ts", source)]),
            {},
        )

    def test_a_line_marked_with_its_reason_is_exempt(self) -> None:
        source = 'expect(log).not.toContain("hunter2"); // allow-text-assert: the access code must not be logged\n'
        self.assertEqual(measure_source([("host/web/src/sign-in/__tests__/login.test.ts", source)]), {})


class DoubleAssertions(unittest.TestCase):
    def test_production_web_code_is_counted_and_a_test_stand_in_is_not(self) -> None:
        source = "const a = x as unknown as Spool;\nconst b = y as unknown as Printer;\n"
        for path in ("apps/printers/web/src/camera.ts", "host/web/src/sign-in/passkey.ts", "shared/web/src/runtime.ts"):
            with self.subTest(path=path):
                self.assertEqual(
                    measure_source([(path, source), ("host/web/workshop/__tests__/fake-api.ts", source)]),
                    {("as-unknown-as", path): 2, ("lines", path): 2},
                )


class Clippy(unittest.TestCase):
    def test_each_ratcheted_lint_is_counted_per_file(self) -> None:
        messages = [
            diagnostic("clippy::unwrap_used", "crates/ai/src/lib.rs", 10),
            diagnostic("clippy::unwrap_used", "crates/ai/src/lib.rs", 20),
            diagnostic("clippy::cast_sign_loss", "crates/ai/src/lib.rs", 30),
            diagnostic("clippy::unwrap_used", "crates/filament/src/weight.rs", 5),
        ]
        self.assertEqual(
            measure_clippy(messages),
            {
                ("clippy::unwrap_used", "crates/ai/src/lib.rs"): 2,
                ("clippy::cast_sign_loss", "crates/ai/src/lib.rs"): 1,
                ("clippy::unwrap_used", "crates/filament/src/weight.rs"): 1,
            },
        )

    def test_a_position_reported_for_two_targets_is_counted_once(self) -> None:
        messages = [diagnostic("clippy::panic", "crates/ai/src/lib.rs", 10)] * 2
        self.assertEqual(measure_clippy(messages), {("clippy::panic", "crates/ai/src/lib.rs"): 1})

    def test_other_lints_dependencies_and_non_diagnostics_are_ignored(self) -> None:
        messages = [
            diagnostic("clippy::needless_return", "crates/ai/src/lib.rs", 1),
            diagnostic("clippy::unwrap_used", "/home/runner/.cargo/registry/src/serde/lib.rs", 1),
            diagnostic("clippy::unwrap_used", "crates/ai/src/lib.rs", 1, primary=False),
            json.dumps({"reason": "compiler-artifact", "target": {"name": "ai"}}),
            json.dumps({"reason": "compiler-message", "message": {"code": None, "spans": []}}),
            "    Finished `dev` profile",
        ]
        self.assertEqual(measure_clippy(messages), {})


class ScopedClippy(unittest.TestCase):
    def check(self, diagnostics: list[str], *, orphan: bool = False) -> tuple[int, str]:
        rule = "clippy::unwrap_used"
        budget = f"{rule} relocated/storage/src/lib.rs 2\n{rule} relocated/prism3d/src/lib.rs 5\n"
        if orphan:
            budget += f"{rule} removed-crate/src/lib.rs 1\n"
        packages = [
            {"id": name, "name": name, "targets": [], "manifest_path": str(ROOT / "relocated" / name / "Cargo.toml")}
            for names in LINT_PACKAGES.values()
            for name in names
        ]
        next(pkg for pkg in packages if pkg["name"] == "prism3d-storage")["manifest_path"] = str(
            ROOT / "relocated/storage/Cargo.toml"
        )
        with (
            TemporaryDirectory() as directory,
            patch("tools.ci.ratchet.workspace_packages", return_value=packages),
            patch("tools.ci.ratchet.run_clippy", return_value=diagnostics) as clippy,
            redirect_stderr(io.StringIO()) as stderr,
        ):
            path = Path(directory) / "budget"
            path.write_text(budget)
            code = main(["clippy", "--owner", "storage", "--budget", str(path)])
            clippy.assert_called_once_with(["-p", "prism3d-storage", "--features", "prism3d-storage/registry"])
            self.assertEqual(path.read_text(), budget)
            return code, stderr.getvalue()

    def test_a_budget_for_an_unselected_package_is_not_treated_as_stale(self) -> None:
        messages = [diagnostic("clippy::unwrap_used", "relocated/storage/src/lib.rs", i) for i in [1, 2]]
        self.assertEqual(self.check(messages), (0, ""))

    def test_selected_entries_must_not_grow_shrink_or_disappear(self) -> None:
        for count in [3, 1, 0]:
            with self.subTest(count=count):
                messages = [diagnostic("clippy::unwrap_used", "relocated/storage/src/lib.rs", i) for i in range(count)]
                code, _ = self.check(messages)
                self.assertEqual(code, 1)

    def test_a_path_with_no_current_package_cannot_hide_a_stale_budget_entry(self) -> None:
        messages = [diagnostic("clippy::unwrap_used", "relocated/storage/src/lib.rs", i) for i in [1, 2]]
        code, _ = self.check(messages, orphan=True)
        self.assertEqual(code, 1)

    def test_scope_cannot_be_used_to_update_or_to_check_source_rules(self) -> None:
        for args in [["clippy", "--update"], ["source"]]:
            with self.subTest(args=args), redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as raised:
                main([*args, "--owner", "storage"])
            self.assertEqual(raised.exception.code, 2)

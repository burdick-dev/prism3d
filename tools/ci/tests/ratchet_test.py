import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci.ratchet import TscFailedError, limit, measure_clippy, measure_source, measure_tsc, tracked_sources
from tools.process import run


def diagnostic(rule: str, path: str, line: int, column: int = 5, primary: bool = True) -> str:
    """Build one Cargo JSON message for a lint at a source position."""
    span = {"file_name": path, "line_start": line, "column_start": column, "is_primary": primary}
    return json.dumps({"reason": "compiler-message", "message": {"code": {"code": rule}, "spans": [span]}})


class Lines(unittest.TestCase):
    def test_each_kind_of_source_has_its_own_limit(self) -> None:
        self.assertEqual(limit("lines", "crates/prism3d/src/printers/store.rs"), 400)
        self.assertEqual(limit("lines", "web/src/workshop/card.tsx"), 250)
        self.assertEqual(limit("lines", "web/src/tokens.css"), 300)

    def test_tests_are_exempt_from_the_length_limit(self) -> None:
        long = "line\n" * 900
        self.assertEqual(
            measure_source(
                [
                    ("crates/filament-service/src/public_api/tests.rs", long),
                    ("crates/filament-service/tests/inventory/main.rs", long),
                    ("web/src/workshop/__tests__/card.test.tsx", long),
                ]
            ),
            {},
        )

    def test_a_source_file_is_measured_by_its_line_count(self) -> None:
        self.assertEqual(
            measure_source([("crates/prism3d/src/app.rs", "line\n" * 401)]),
            {("lines", "crates/prism3d/src/app.rs"): 401},
        )

    def test_tracked_app_and_host_service_sources_are_measured_with_the_rust_limit(self) -> None:
        sources = [Path("host/service/src/lib.rs"), Path("apps/printers/service/src/preferences/store.rs")]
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
        for path in ("apps/sample/web/src/probe.ts", "host/web/src/session.ts", "shared/web/src/config.ts"):
            with self.subTest(path=path):
                self.assertEqual(measure_source([(path, "// line\n" * 251)]), {("lines", path): 251})
                self.assertEqual(limit("lines", path), 250)
        self.assertEqual(limit("lines", "apps/sample/web/src/elements/record/__tests__/record.test.ts"), 0)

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
            measure_source([("web/src/workshop/__tests__/camera.test.tsx", source), ("e2e/workshop.spec.ts", source)]),
            {
                ("text-assert", "web/src/workshop/__tests__/camera.test.tsx"): 4,
                ("text-assert", "e2e/workshop.spec.ts"): 4,
            },
        )

    def test_membership_in_a_collection_of_values_is_not_counted(self) -> None:
        source = "expect(codes).toContain(spool.code);\nexpect(states).toEqual([ready]);\n"
        self.assertEqual(measure_source([("web/src/filament/__tests__/list.test.tsx", source)]), {})

    def test_a_line_marked_with_its_reason_is_exempt(self) -> None:
        source = 'expect(log).not.toContain("hunter2"); // allow-text-assert: the access code must not be logged\n'
        self.assertEqual(measure_source([("web/src/sign-in/__tests__/login.test.tsx", source)]), {})


class DoubleAssertions(unittest.TestCase):
    def test_production_web_code_is_counted_and_a_test_stand_in_is_not(self) -> None:
        source = "const a = x as unknown as Spool;\nconst b = y as unknown as Printer;\n"
        self.assertEqual(
            measure_source([("web/src/sign-in/passkey.ts", source), ("web/src/__tests__/fake-api.ts", source)]),
            {("as-unknown-as", "web/src/sign-in/passkey.ts"): 2, ("lines", "web/src/sign-in/passkey.ts"): 2},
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


class Tsc(unittest.TestCase):
    INDEX = "src/card.tsx(4,9): error TS2532: Object is possibly 'undefined'."

    def test_each_flag_is_counted_per_file_from_the_repository_root(self) -> None:
        runs = [
            (
                "noUncheckedIndexedAccess",
                "web",
                2,
                [self.INDEX, "src/card.tsx(9,1): error TS18048: 'spool' is possibly 'undefined'."],
            ),
            (
                "exactOptionalPropertyTypes",
                "web",
                2,
                ["src/card.tsx(4,9): error TS2375: Type '{ note: undefined; }' is not assignable to type 'Draft'."],
            ),
            (
                "exactOptionalPropertyTypes",
                "e2e",
                2,
                ["workshop.spec.ts(2,3): error TS2375: Type '{ note: undefined; }' is not assignable to type 'Draft'."],
            ),
        ]
        self.assertEqual(
            measure_tsc(runs),
            {
                ("tsc::noUncheckedIndexedAccess", "web/src/card.tsx"): 2,
                ("tsc::exactOptionalPropertyTypes", "web/src/card.tsx"): 1,
                ("tsc::exactOptionalPropertyTypes", "e2e/workshop.spec.ts"): 1,
            },
        )

    def test_a_file_two_projects_include_is_counted_once_under_its_own_path(self) -> None:
        error = "(4,9): error TS2532: Object is possibly 'undefined'."
        runs = [
            ("noUncheckedIndexedAccess", "shared/web", 2, ["../../host/web/src/session.ts" + error]),
            ("noUncheckedIndexedAccess", "host/web", 2, ["src/session.ts" + error]),
        ]
        self.assertEqual(measure_tsc(runs), {("tsc::noUncheckedIndexedAccess", "host/web/src/session.ts"): 1})

    def test_the_lines_that_continue_an_error_are_not_counted(self) -> None:
        lines = [self.INDEX, "  Type 'undefined' is not assignable to type 'Spool'.", ""]
        self.assertEqual(
            measure_tsc([("noUncheckedIndexedAccess", "web", 2, lines)]),
            {("tsc::noUncheckedIndexedAccess", "web/src/card.tsx"): 1},
        )

    def test_a_compiler_that_could_not_check_the_project_is_not_read_as_no_errors(self) -> None:
        lines = ["error TS2688: Cannot find type definition file for 'bun'."]
        with self.assertRaises(TscFailedError) as failed:
            measure_tsc([("exactOptionalPropertyTypes", "web", 2, lines)])
        self.assertEqual(failed.exception.project, "web")

    def test_a_file_with_an_error_and_no_entry_is_over_the_limit_of_zero(self) -> None:
        self.assertEqual(limit("tsc::exactOptionalPropertyTypes", "web/src/card.tsx"), 0)

    def test_a_run_that_was_stopped_part_way_is_not_read_as_fewer_errors(self) -> None:
        for status in (-15, 137, 1):
            with self.subTest(status=status), self.assertRaises(TscFailedError):
                measure_tsc([("exactOptionalPropertyTypes", "web", status, [self.INDEX] if status != 1 else [])])

    def test_a_clean_run_counts_nothing(self) -> None:
        self.assertEqual(measure_tsc([("exactOptionalPropertyTypes", "e2e", 0, [])]), {})

import os
import unittest
from contextlib import chdir, redirect_stderr, redirect_stdout
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.ci.coverage.file_floors import web_source
from tools.ci.coverage.web_lcov import Record, code_lines, complete, main, parse_lcov

MEASURED = "SF:host/web/src/card.tsx\nDA:1,4\nDA:2,0\nLF:2\nLH:1\nend_of_record\n"
SCREEN = "import { x } from './x';\n\n// a comment\nexport function Screen() {\n  return x;\n}\n"


class WebLcov(unittest.TestCase):
    def test_a_measured_path_is_left_at_the_repository_root(self) -> None:
        completed = complete(MEASURED, {"host/web/src/card.tsx": SCREEN})
        self.assertEqual(parse_lcov(completed.text), [Record("host/web/src/card.tsx", ((1, 4), (2, 0)))])
        self.assertEqual(completed.missing, ())

    def test_shared_source_imported_by_both_harnesses_counts_each_line_once(self) -> None:
        path = "shared/web/src/placement.ts"
        release = f"SF:{path}\nDA:1,4\nDA:2,0\nLF:2\nLH:1\nend_of_record\n"
        elements = f"SF:{path}\nDA:1,0\nDA:2,5\nLF:2\nLH:1\nend_of_record\n"
        completed = complete(release, {path: SCREEN}, elements)
        self.assertEqual(parse_lcov(completed.text), [Record(path, ((1, 4), (2, 5)))])
        self.assertEqual(completed.missing, ())

    def test_a_source_file_no_test_imports_counts_every_code_line_at_zero(self) -> None:
        completed = complete(MEASURED, {"host/web/src/card.tsx": SCREEN, "host/web/src/screen.tsx": SCREEN})
        self.assertEqual(completed.missing, ("host/web/src/screen.tsx",))
        self.assertEqual(
            parse_lcov(completed.text),
            [
                Record("host/web/src/card.tsx", ((1, 4), (2, 0))),
                Record("host/web/src/screen.tsx", ((1, 0), (4, 0), (5, 0))),
            ],
        )

    def test_blank_lines_comments_and_a_lone_closing_bracket_are_not_code(self) -> None:
        source = "\n".join(
            ["const a = [", "  1,", "];", "", "  // note", "/* block", " * middle", " */", "})", "});", "},", "f();"]
        )
        self.assertEqual(code_lines(source), [1, 2, 9, 10, 12])

    def test_a_block_comment_line_without_a_leading_star_is_not_code(self) -> None:
        self.assertEqual(code_lines("/*\nExplanation only\n*/\nrun();\n/* one line */\nstop();"), [4, 6])

    def test_a_glob_inside_code_does_not_open_a_comment(self) -> None:
        self.assertEqual(code_lines('const all = "src/**/*.ts";\nrun();'), [1, 2])

    def test_tests_test_helpers_entry_points_and_other_files_are_not_sources(self) -> None:
        self.assertTrue(web_source("host/web/src/workshop-release.ts"))
        self.assertFalse(web_source("web/src/workshop-release.ts"))
        for path in [
            "host/web/src/card.test.tsx",
            "host/web/src/api.test.ts",
            "host/web/src/__tests__/fake-api.ts",
            "host/web/workshop/entry.ts",
            "host/web/src/vendor.d.ts",
            "host/web/src/styles.css",
        ]:
            with self.subTest(path=path):
                self.assertFalse(web_source(path))

    def test_both_reports_are_assembled_and_an_unmeasured_element_is_counted_at_zero(self) -> None:
        app = "apps/filament/web/src/elements"
        with TemporaryDirectory() as directory, chdir(directory):
            for path, text in {
                "host/web/src/release.ts": "export const ready = 1;\n",
                f"{app}/measured.ts": "export const ready = 2;\n",
                f"{app}/unmeasured.ts": "// No test imports this file.\nexport const ready = 3;\n",
                "host/web/src/main.ts": "mount();\n",
                "release.info": "SF:host/web/src/release.ts\nDA:1,2\nLF:1\nLH:1\nend_of_record\n",
                "elements.info": f"SF:{app}/measured.ts\nDA:1,3\nLF:1\nLH:1\nend_of_record\n",
            }.items():
                Path(path).parent.mkdir(parents=True, exist_ok=True)
                Path(path).write_text(text, encoding="utf-8")
            with Path(os.devnull).open("w", encoding="utf-8") as quiet, redirect_stdout(quiet):
                self.assertEqual(main(["release.info", "elements.info"]), 0)
            self.assertEqual(
                parse_lcov(Path("release.info").read_text(encoding="utf-8")),
                [
                    Record("host/web/src/release.ts", ((1, 2),)),
                    Record(f"{app}/measured.ts", ((1, 3),)),
                    Record(f"{app}/unmeasured.ts", ((2, 0),)),
                ],
            )

    def test_a_named_elements_report_that_is_absent_is_refused_and_the_report_is_left_alone(self) -> None:
        with TemporaryDirectory() as directory, chdir(directory):
            Path("release.info").write_text(MEASURED, encoding="utf-8")
            with Path(os.devnull).open("w", encoding="utf-8") as quiet, redirect_stderr(quiet):
                self.assertEqual(main(["release.info", "missing.info"]), 1)
            self.assertEqual(Path("release.info").read_text(encoding="utf-8"), MEASURED)

    def test_the_report_is_completed_in_place_from_the_web_sources_on_disk(self) -> None:
        with TemporaryDirectory() as directory, chdir(directory):
            for path, text in {
                "host/web/src/card.tsx": SCREEN,
                "host/web/src/deep/screen.tsx": SCREEN,
                "host/web/src/deep/screen.test.tsx": SCREEN,
                "host/web/src/__tests__/helper.ts": SCREEN,
                "host/web/src/main.ts": SCREEN,
                "shared/web/tokens.css": "a {}",
            }.items():
                Path(path).parent.mkdir(parents=True, exist_ok=True)
                Path(path).write_text(text, encoding="utf-8")
            report = Path("coverage/release/lcov.info")
            report.parent.mkdir(parents=True)
            report.write_text(MEASURED, encoding="utf-8")
            with Path(os.devnull).open("w", encoding="utf-8") as quiet, redirect_stdout(quiet):
                status = main([str(report)])
            self.assertEqual(status, 0)
            self.assertEqual(
                parse_lcov(report.read_text(encoding="utf-8")),
                [
                    Record("host/web/src/card.tsx", ((1, 4), (2, 0))),
                    Record("host/web/src/deep/screen.tsx", ((1, 0), (4, 0), (5, 0))),
                ],
            )


if __name__ == "__main__":
    unittest.main()

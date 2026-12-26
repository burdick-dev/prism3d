import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.design.figma_tokens import Kind, Problem
from tools.design.tests.figma_tokens_test import export, size, text_style, variable
from tools.design.tests.token_outputs_test import CANVAS_TEXT, DOCUMENT_TEXT, rows, rules
from tools.design.token_outputs import CANVAS, DOCUMENT, EXPORT, STYLESHEET
from tools.design.tokens import import_dump, main, stale


class Checkout(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        for path, text in ((CANVAS, CANVAS_TEXT), (DOCUMENT, DOCUMENT_TEXT), (STYLESHEET, ""), (EXPORT, "")):
            (self.root / path).parent.mkdir(parents=True, exist_ok=True)
            (self.root / path).write_text(text)
        self.dump = self.root / "dump.json"
        self.write_dump([variable("bg"), variable("ink")])

    def write_dump(self, variables: list[dict[str, object]]) -> None:
        self.dump.write_text(json.dumps(export(variables, [text_style()])))

    def run_tool(self, *arguments: str) -> int:
        return main([*arguments, "--root", str(self.root)])

    def test_importing_a_dump_writes_the_export_and_every_generated_file(self) -> None:
        self.assertEqual(self.run_tool("import", str(self.dump)), 0)
        self.assertEqual(stale(self.root), [])
        self.assertEqual(rules((self.root / STYLESHEET).read_text())[":root"]["--ink"], "#23262d")
        self.assertEqual(self.run_tool("check"), 0)

    def test_sizes_scale_with_type_except_for_the_fixed_pill(self) -> None:
        dump = json.loads(self.dump.read_text())
        dump["sizes"]["variables"].extend([size("radius/pill", 999), size("space/20", 20)])
        self.dump.write_text(json.dumps(dump))
        self.assertEqual(self.run_tool("import", str(self.dump)), 0)
        light = rules((self.root / STYLESHEET).read_text())[":root"]
        self.assertEqual(light["--space-20"], "1.25rem")
        self.assertEqual(light["--radius-md"], "0.5rem")
        self.assertEqual(light["--radius-pill"], "999px")
        text = (self.root / DOCUMENT).read_text()
        self.assertEqual(rows(text, "space")[1], ["`--space-20`", "20", "`1.25rem`", "A tile's gap"])
        self.assertEqual(rows(text, "radius")[1], ["`--radius-pill`", "999", "`999px`", "A tile's gap"])
        self.assertEqual(stale(self.root), [])

    def test_a_group_split_by_another_token_in_figma_still_imports_to_current_files(self) -> None:
        split = [variable("bg"), variable("status/printing"), variable("ink"), variable("status/paused")]
        self.write_dump(split)
        self.assertEqual(self.run_tool("import", str(self.dump)), 0)
        self.assertEqual(stale(self.root), [])
        self.assertEqual(
            list(rules((self.root / STYLESHEET).read_text())[":root"])[:3],
            ["--status-printing", "--status-paused", "--ink"],
        )

    def test_a_non_ascii_description_is_written_as_utf_8_whatever_the_locale(self) -> None:
        self.write_dump([variable("bg"), variable("ink", description="Caf\u00e9")])
        self.assertEqual(self.run_tool("import", str(self.dump)), 0)
        self.assertEqual(
            json.loads((self.root / EXPORT).read_bytes().decode("utf-8"))["color"]["ink"]["$description"], "Café"
        )
        self.assertEqual(stale(self.root), [])

    def test_a_hand_edit_to_a_generated_file_or_the_export_fails_the_check_until_generated_again(self) -> None:
        self.run_tool("import", str(self.dump))
        for path in (STYLESHEET, CANVAS, DOCUMENT, EXPORT):
            with self.subTest(path=path):
                target = self.root / path
                target.write_text(target.read_text().replace("#23262d", "#23262e").replace("  ", "   ", 1))
                self.assertIn(path, stale(self.root))
                self.assertEqual(self.run_tool("check"), 1)
                self.run_tool("import", str(self.dump))
                self.assertEqual(stale(self.root), [])

    def test_a_changed_value_in_the_export_reaches_the_stylesheet_only_after_generating(self) -> None:
        self.run_tool("import", str(self.dump))
        export_file = self.root / EXPORT
        export_file.write_text(export_file.read_text().replace('"$value": "#23262d"', '"$value": "#101010"'))
        self.assertEqual(stale(self.root), [STYLESHEET, CANVAS, DOCUMENT])
        self.assertEqual(self.run_tool("generate"), 0)
        self.assertEqual(stale(self.root), [])
        self.assertEqual(rules((self.root / STYLESHEET).read_text())[":root"]["--ink"], "#101010")

    def test_a_dump_with_a_problem_writes_nothing(self) -> None:
        self.run_tool("import", str(self.dump))
        before = {path: (self.root / path).read_text() for path in (EXPORT, STYLESHEET, CANVAS, DOCUMENT)}
        self.write_dump([variable("bg"), variable("ink", values={"Light": [0, 0, 0, 0.5], "Dark": [0, 0, 0, 1]})])
        self.assertEqual(import_dump(self.root, self.dump), [Problem(Kind.TRANSLUCENT, "ink")])
        self.assertEqual(self.run_tool("import", str(self.dump)), 1)
        self.assertEqual({path: (self.root / path).read_text() for path in before}, before)

    def test_a_missing_or_unreadable_export_fails_without_a_traceback(self) -> None:
        self.assertEqual(self.run_tool("check"), 1)
        (self.root / EXPORT).unlink()
        self.assertEqual(self.run_tool("generate"), 1)
        self.dump.write_text("not json")
        self.assertEqual(self.run_tool("import", str(self.dump)), 1)

    def test_import_needs_a_dump_and_the_other_commands_take_none(self) -> None:
        for arguments in (["import"], ["check", str(self.dump)]):
            with self.subTest(arguments=arguments), self.assertRaises(SystemExit):
                self.run_tool(*arguments)


class Repository(unittest.TestCase):
    def test_the_committed_export_and_generated_files_are_current(self) -> None:
        self.assertEqual(main(["check"]), 0)

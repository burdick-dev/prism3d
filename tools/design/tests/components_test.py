import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from tools.design.components import COMPONENT_BUDGET, SPEC, InvalidSpecError, Problem, check_budget, parse, process
from tools.design.figma_tokens import from_text
from tools.design.token_outputs import EXPORT
from tools.process import ROOT, run

TOKENS = from_text((ROOT / EXPORT).read_text(encoding="utf-8"))


def dump(**changes: object) -> dict[str, Any]:
    root = {
        "width": 90.5,
        "height": "HUG",
        "fill": None,
        "stroke": "ink",
        "radius": "radius/lg",
        "gap": 1,
        "padding": [0, "space/12", 0, 14],
        **changes,
    }
    parts = {
        "root": root,
        "label": {"fill": "ink", "text": "Card title"},
        "focus": {"stroke": "ink", "outline": 2, "offset": 2},
    }
    return {
        "other": ["Unbuilt"],
        "sizes": {"radius/lg": 10, "space/12": 12},
        "components": {"Card": {"state=focus": parts}},
    }


class Import(unittest.TestCase):
    def test_invalid_import_preserves_previous_export_then_recovers_with_bound_and_exceptional_sizes(self) -> None:
        with TemporaryDirectory() as directory:
            root = Path(directory)
            (root / EXPORT).parent.mkdir(parents=True)
            (root / EXPORT).write_bytes((ROOT / EXPORT).read_bytes())
            (root / SPEC).write_text("{}")
            transfer = root / "transfer.json"
            transfer.write_text(json.dumps(dump(stroke="missing")))
            with self.assertRaises(InvalidSpecError) as failure:
                process(root, transfer)
            self.assertEqual(failure.exception.problem, Problem.TOKEN)
            self.assertEqual(json.loads((root / SPEC).read_text()), {})
            transfer.write_text(json.dumps(dump()))
            process(root, transfer)
            process(root, None)
            self.assertEqual(json.loads((root / SPEC).read_text()), dump())

    def test_invalid_bindings_and_layout_modes_are_not_silently_skipped(self) -> None:
        cases: tuple[tuple[dict[str, Any], Problem], ...] = (
            (dump(fill="missing"), Problem.TOKEN),
            (dump(gap="radius/lg"), Problem.SIZE),
            (dump(radius="radius/unknown"), Problem.SIZE),
            (dump() | {"sizes": {"radius/lg": 11, "space/12": 12}}, Problem.SIZE),
            (dump() | {"sizes": {"radius/lg": 10, "space/12": 12, "space/14": 14}}, Problem.SIZE),
            (dump(height="AUTO"), Problem.SIZE),
            (dump(width=True), Problem.SIZE),
            (dump(padding=[10, 12]), Problem.SHAPE),
            (dump(strokes=[]), Problem.SHAPE),
            (dump() | {"other": ["Card"]}, Problem.DUPLICATE),
            (dump() | {"components": {"Card": {"focus": {}}}}, Problem.VARIANT),
        )
        for document, problem in cases:
            with self.subTest(document=document), self.assertRaises(InvalidSpecError) as error:
                parse(json.dumps(document), TOKENS)
            self.assertEqual(error.exception.problem, problem)

    def test_refuses_unknown_text_and_repeated_json_keys(self) -> None:
        document = dump()
        document["components"]["Card"]["state=focus"]["label"]["text"] = "Other"
        with self.assertRaises(InvalidSpecError) as failure:
            parse(json.dumps(document), TOKENS)
        self.assertEqual(failure.exception.problem, Problem.TOKEN)
        with self.assertRaises(InvalidSpecError) as repeated:
            parse('{"sizes": {}, "sizes": {}}', TOKENS)
        self.assertEqual(repeated.exception.problem, Problem.DUPLICATE)

    def test_budget_may_only_drop_entries_after_introduction(self) -> None:
        with TemporaryDirectory() as directory:
            root = Path(directory)
            run(["git", "init", "-q"], cwd=root)
            path = root / COMPONENT_BUDGET
            path.parent.mkdir(parents=True)
            path.write_text("first\nsecond\n")
            run(["git", "add", COMPONENT_BUDGET], cwd=root)
            run(["git", "-c", "user.name=Example", "-c", "user.email=a@example.org", "commit", "-qm", "base"], cwd=root)
            path.write_text("first\nthird\n")
            with self.assertRaises(InvalidSpecError) as failure:
                check_budget(root, "HEAD")
            self.assertEqual((failure.exception.problem, failure.exception.subject), (Problem.GROWTH, "third"))
            path.write_text("first\n")
            check_budget(root, "HEAD")
            self.assertEqual(path.read_text().splitlines(), ["first"])

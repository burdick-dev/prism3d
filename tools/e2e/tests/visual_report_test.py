import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.e2e.visual_report import write_report
from tools.process import ToolError


class VisualReport(unittest.TestCase):
    def setUp(self) -> None:
        self.root = Path(self.enterContext(TemporaryDirectory()))
        self.report = self.root / "report"
        self.report.mkdir()
        for side in ("before", "after"):
            for profile in ("desktop-light", "phone-dark"):
                path = self.root / side / "fleet" / profile
                path.parent.mkdir(exist_ok=True, parents=True)
                path.with_suffix(".png").write_bytes(b"original")
                self.record(path, {"padding": "12px", "x": "8px"})
        self.phone = self.root / "after/fleet/phone-dark"

    def record(self, path: Path, properties: dict[str, str] | None) -> None:
        card = {"properties": properties, "sources": ["card.css"]}
        path.with_suffix(".json").write_text(json.dumps({"card": card}))

    def changes(self) -> list[dict[str, object]]:
        write_report(self.root, self.report, "main-sha", ["fleet"])
        report = json.loads((self.report / "report.json").read_text())
        self.assertEqual((report["version"], report["base"]), (1, "main-sha"))
        changes: list[dict[str, object]] = report["changes"]
        return changes

    def test_identical_renders_give_an_empty_report_each_time(self) -> None:
        for _ in range(2):
            self.assertEqual(self.changes(), [])

    def test_padding_edit_identifies_only_the_changed_screen_and_both_images(self) -> None:
        self.record(self.phone, {"padding": "16px", "x": "8px"})
        self.phone.with_suffix(".png").write_bytes(b"changed")
        (change,) = self.changes()
        self.assertEqual(
            change,
            {
                "screen": "fleet",
                "profile": "phone-dark",
                "before": "before/fleet/phone-dark.png",
                "after": "after/fleet/phone-dark.png",
                "imageChanged": True,
                "properties": [
                    {
                        "element": "card",
                        "property": "padding",
                        "before": "12px",
                        "after": "16px",
                        "sources": ["card.css"],
                        "description": "card padding 12px → 16px",
                    }
                ],
            },
        )
        self.assertEqual((self.report / "before/fleet/phone-dark.png").read_bytes(), b"original")
        self.assertEqual((self.report / "after/fleet/phone-dark.png").read_bytes(), b"changed")

    def test_unmapped_paint_change_keeps_the_images_without_claiming_a_property(self) -> None:
        self.phone.with_suffix(".png").write_bytes(b"changed")
        (change,) = self.changes()
        self.assertEqual((change["imageChanged"], change["properties"]), (True, []))

    def test_a_missing_target_is_a_difference_not_a_broken_render(self) -> None:
        self.record(self.phone, None)
        (change,) = self.changes()
        self.assertEqual(
            change["properties"],
            [
                {
                    "element": "card",
                    "property": "present",
                    "before": "True",
                    "after": "False",
                    "sources": ["card.css"],
                    "description": "card present True → False",
                }
            ],
        )

    def test_unreadable_records_do_not_count_as_empty_renders(self) -> None:
        malformed: list[object] = [{}, {"card": {"properties": [], "sources": []}}, {"card": {"properties": None}}]
        for record in malformed:
            with self.subTest(record=record), self.assertRaises(ToolError):
                self.phone.with_suffix(".json").write_text(json.dumps(record))
                self.changes()

    def test_layout_change_survives_an_identical_image(self) -> None:
        self.record(self.phone, {"padding": "12px", "x": "8.25px"})
        (change,) = self.changes()
        self.assertEqual(change["imageChanged"], False)
        self.assertEqual(
            change["properties"],
            [
                {
                    "element": "card",
                    "property": "x",
                    "before": "8px",
                    "after": "8.25px",
                    "sources": ["card.css"],
                    "description": "card x 8px → 8.25px",
                }
            ],
        )

    def test_missing_image_blocks_publication_until_recaptured(self) -> None:
        image = self.phone.with_suffix(".png")
        image.unlink()
        with self.assertRaises(ToolError):
            self.changes()
        self.assertFalse((self.report / "report.json").exists())
        image.write_bytes(b"original")
        self.assertEqual(self.changes(), [])

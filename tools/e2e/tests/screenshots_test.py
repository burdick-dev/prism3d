"""Check publication and stale-file reporting without running a browser or Docker."""

import os
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.e2e import sandbox, screenshots
from tools.process import ROOT, ToolError

PNG = b"\x89PNG\r\n\x1a\n"


class Screenshots(unittest.TestCase):
    def setUp(self) -> None:
        self.root = Path(self.enterContext(TemporaryDirectory()))
        self.output = self.root / screenshots.OUTPUT
        (self.output / "product").mkdir(parents=True)
        self.expected = {}
        for screen in ("printers", "spools", "detail"):
            for size in ("desk", "phone"):
                for theme in ("light", "dark"):
                    name = f"{screen}-{size}-{theme}.png"
                    self.expected[Path("site/src/assets/product") / name] = Path("product") / name
        self.expected[Path("apps/printers/help/detail-desk-light.png")] = Path("product/detail-desk-light.png")
        self.expected[Path("apps/filament/help/library-label.png")] = Path("library-label.png")
        self.expected[Path("apps/projects/help/revision-map.png")] = Path("revision-map.png")
        for source in self.expected.values():
            (self.output / source).write_bytes(PNG + bytes(source))

    def test_write_publishes_only_named_files_and_both_printer_destinations(self) -> None:
        (self.output / "unrelated.png").write_bytes(PNG)
        self.assertCountEqual(screenshots.refresh(self.root, write=True), self.expected)
        self.assertFalse((self.root / "unrelated.png").exists())
        for destination, source in self.expected.items():
            self.assertEqual((self.root / destination).read_bytes(), PNG + bytes(source))
        self.assertEqual(screenshots.refresh(self.root, write=True), [])

    def test_report_is_advisory_and_never_writes_missing_or_stale_assets(self) -> None:
        screenshots.refresh(self.root, write=True)
        missing = Path("apps/projects/help/revision-map.png")
        stale = Path("apps/printers/help/detail-desk-light.png")
        (self.root / missing).unlink()
        (self.root / stale).write_bytes(b"old")
        warnings = self.root / "warnings"
        warnings.mkdir()
        with patch.dict(os.environ, {"RWX_WARNINGS": str(warnings)}, clear=True):
            screenshots.finish(self.root, write=False)
            self.assertTrue((warnings / "screenshots").is_file())
            self.assertCountEqual(screenshots.refresh(self.root, write=False), [missing, stale])
            self.assertFalse((self.root / missing).exists())
            self.assertEqual((self.root / stale).read_bytes(), b"old")
            self.assertCountEqual(screenshots.refresh(self.root, write=True), [missing, stale])
            self.assertEqual(screenshots.refresh(self.root, write=False), [])

    def test_incomplete_or_invalid_capture_stops_before_any_publication(self) -> None:
        last = self.output / "revision-map.png"
        last.unlink()
        for payload in (None, b"not a PNG"):
            if payload:
                last.write_bytes(payload)
            with self.assertRaises(ToolError):
                screenshots.finish(self.root, write=True)
            self.assertFalse((self.root / "site").exists())
            self.assertFalse((self.root / "apps").exists())

    def test_only_an_explicit_complete_local_run_can_update_files(self) -> None:
        with (
            patch.object(sandbox, "exit_on_signals"),
            patch.object(sandbox, "run"),
            patch.object(sandbox, "run_sandbox") as capture,
            patch.object(screenshots, "finish") as finish,
        ):
            self.assertEqual(sandbox.main(["screenshots", "--grep", "detail"]), 1)
            capture.assert_not_called()
            for args in ([], ["--reporter=line,json"], ["--write"]):
                self.assertEqual(sandbox.main(["screenshots", *args]), 0)
                suite, forwarded = capture.call_args.args
                self.assertEqual(suite.suite.config, "site.capture.config.ts")
                self.assertEqual(forwarded, [] if "--write" in args else args)
                finish.assert_called_once_with(ROOT, write="--write" in args)
                finish.reset_mock()
            capture.side_effect = ToolError("browser failed")
            self.assertEqual(sandbox.main(["screenshots", "--write"]), 1)
            finish.assert_not_called()

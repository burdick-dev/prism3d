import io
import json
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci.lit_build import (
    CONFIG,
    EXTERNAL,
    MANIFEST,
    PROBE,
    SPOOL,
    Gate,
    StaleGateError,
    check_gate,
    copy_workspace,
    gates,
)
from tools.process import ROOT, ToolError

SOURCES = [(ROOT / name).read_text() for name in (SPOOL, MANIFEST, CONFIG)]
PASS = ("python3", "-c", "")
FAIL = ("python3", "-c", "raise SystemExit(1)")


class Gates(unittest.TestCase):
    def test_disposable_build_keeps_help_beside_the_app_without_copying_build_output(self) -> None:
        with TemporaryDirectory() as directory, patch("tools.ci.lit_build.WORKSPACE", ()):
            source = Path(directory) / "source"
            fixture = Path(directory) / "fixture"
            app = source / "apps/filament"
            (app / "web/dist").mkdir(parents=True)
            (app / "web/manifest.json").write_text('{"id":"filament","help":["filament.places"]}')
            (app / "help/places/dist").mkdir(parents=True)
            page = b"![Shelf](dist/shelf.png)"
            (app / "help/places/guide.md").write_bytes(page)
            (app / "help/places/dist/shelf.png").write_bytes(b"\x89PNG")
            (app / "service").mkdir()

            copy_workspace(source, fixture)

            copied = fixture / "apps/filament"
            self.assertEqual({path.name for path in copied.iterdir()}, {"web", "help"})
            self.assertFalse((copied / "web/dist").exists())
            self.assertEqual(json.loads((copied / "web/manifest.json").read_text())["help"], ["filament.places"])
            self.assertEqual((copied / "help/places/guide.md").read_bytes(), page)
            self.assertEqual((copied / "help/places/dist/shelf.png").read_bytes(), b"\x89PNG")

    def test_the_copied_workspace_keeps_the_biome_config_and_its_local_plugins(self) -> None:
        with TemporaryDirectory() as directory:
            fixture = Path(directory)
            copy_workspace(ROOT, fixture)
            config = json.loads((ROOT / "biome.json").read_text())
            self.assertEqual(json.loads((fixture / "biome.json").read_text()), config)
            for plugin in config.get("plugins", []):
                path = plugin if isinstance(plugin, str) else plugin["path"]
                if path.endswith(".grit"):
                    with self.subTest(path=path):
                        self.assertEqual((fixture / path).read_bytes(), (ROOT / path).read_bytes())

    def test_every_gate_changes_the_workspace_as_it_stands_in_this_checkout(self) -> None:
        originals = dict(zip((SPOOL, MANIFEST, CONFIG), SOURCES, strict=True))
        broken = gates(*SOURCES)
        self.assertEqual(len(broken), 25)
        for gate in broken:
            for name, text in gate.files.items():
                with self.subTest(gate=gate.label, name=name):
                    self.assertNotEqual(text, originals.get(name))

    def test_the_duplicate_tag_gate_publishes_the_same_element_twice(self) -> None:
        duplicate = next(gate for gate in gates(*SOURCES) if gate.label == "duplicate published tag")
        tags = [element["tag"] for element in json.loads(duplicate.files[MANIFEST])["elements"]]
        self.assertEqual(tags.count("filament-spool"), 2)
        self.assertEqual(len(tags) - len(set(tags)), 1)

    def test_a_source_the_edit_no_longer_matches_is_reported_and_not_skipped(self) -> None:
        spool, manifest, config = SOURCES
        with self.assertRaises(StaleGateError) as stale:
            gates(spool, manifest, config.replace(EXTERNAL, "external: [lit]"))
        self.assertEqual(stale.exception.path, CONFIG)


class CheckGate(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.fixture = Path(directory.name)
        (self.fixture / "kept.ts").write_text("original")

    def files(self) -> dict[str, str]:
        return {
            path.relative_to(self.fixture).as_posix(): path.read_text()
            for path in self.fixture.rglob("*")
            if path.is_file()
        }

    def test_a_rejected_workspace_is_put_back_as_it_was(self) -> None:
        with redirect_stdout(io.StringIO()):
            check_gate(Gate("broken", {"kept.ts": "changed", PROBE: "added"}, command=FAIL), self.fixture, {})
        self.assertEqual(self.files(), {"kept.ts": "original"})

    def test_a_gate_that_lets_the_broken_workspace_through_fails_and_still_restores_it(self) -> None:
        with self.assertRaises(ToolError):
            check_gate(Gate("let through", {"kept.ts": "changed"}, command=PASS), self.fixture, {})
        self.assertEqual(self.files(), {"kept.ts": "original"})

    def test_a_gate_whose_other_check_stops_passing_fails(self) -> None:
        with self.assertRaises(ToolError):
            check_gate(Gate("wrong reason", {PROBE: "added"}, command=FAIL, still_passes=FAIL), self.fixture, {})

    def test_a_nonzero_exit_without_the_required_diagnostic_does_not_prove_rejection(self) -> None:
        with self.assertRaises(ToolError):
            check_gate(Gate("wrong reason", {PROBE: "added"}, command=FAIL, diagnostic="guard"), self.fixture, {})
        self.assertEqual(self.files(), {"kept.ts": "original"})

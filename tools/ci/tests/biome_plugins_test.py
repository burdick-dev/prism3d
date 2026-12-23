"""Exercise the configured Biome plugins with small, invented inputs."""

import json
import shutil
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from tools import process

BIOME = process.ROOT / "node_modules/.bin/biome"
RULES = Path("tools/ci/biome")
UPLOADS = Path("apps/projects/web/src/elements/print-uploads")


@unittest.skipUnless(BIOME.is_file(), "Biome is installed by the lint job")
class BiomePlugins(unittest.TestCase):
    def lint(self, path: Path, source: str) -> tuple[int, list[int]]:
        with TemporaryDirectory() as directory:
            root = Path(directory)
            shutil.copyfile(process.ROOT / "biome.json", root / "biome.json")
            shutil.copytree(process.ROOT / RULES, root / RULES)
            fixture = root / path
            fixture.parent.mkdir(parents=True)
            fixture.write_text(source, encoding="utf-8")
            result = process.run(
                [BIOME, "lint", "--only=plugin", "--vcs-enabled=false", "--reporter=json", path],
                cwd=root,
                capture=True,
                check=False,
            )
        self.assertIn(result.returncode, (0, 1), result.stderr)
        diagnostics = json.loads(result.stdout)["diagnostics"]
        lines = sorted(diagnostic["location"]["start"]["line"] for diagnostic in diagnostics)
        return result.returncode, lines

    def test_direct_feedback_copy_is_rejected_even_if_the_expectation_is_named(self) -> None:
        source = (
            'const warning = "Try again later.";\n'
            'expect((await screen.findByRole("alert")).textContent).toEqual(warning);\n'
            'expect(screen.getByRole("status").textContent?.trim()).toBe("Saved.");\n'
            'expect(await card.getByRole("alert").innerText()).toStrictEqual(warning);\n'
            'expect(screen.getByRole("alert").getAttribute("data-error")).toBe("write_refused");\n'
            'expect(screen.getByRole("link", { name: "clip.3mf" }).textContent).toBe("clip.3mf");\n'
            "expect(remainingGrams).toBe(750);\n"
            "expect(reply.status).toBe(204);\n"
        )
        self.assertEqual(self.lint(UPLOADS / "__tests__/fixture.test.ts", source), (1, [2, 3, 4]))
        self.assertEqual(self.lint(Path("apps/projects/web/src/__tests__/fixture.test.ts"), source), (0, []))

    def test_literal_production_timer_delays_are_rejected_but_values_and_named_policy_pass(self) -> None:
        source = (
            "const RETRY_DELAY_MS = 250;\n"
            "setTimeout(retry, RETRY_DELAY_MS);\n"
            "setTimeout(retry, 60);\n"
            "window.setInterval(poll, 1_000);\n"
            "AbortSignal.timeout(30_000);\n"
            "AbortSignal.timeout(RETRY_DELAY_MS);\n"
            "slice(bytes, 3);\n"
            "expect(reads).toBe(3);\n"
            "globalThis.setTimeout(retry, 250, request);\n"
        )
        self.assertEqual(self.lint(UPLOADS / "fixture.ts", source), (1, [3, 4, 5, 9]))
        self.assertEqual(self.lint(UPLOADS / "__tests__/fixture.test.ts", source), (0, []))

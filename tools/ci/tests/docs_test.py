import io
import json
import unittest
from contextlib import redirect_stderr
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci.docs import check, main

JUSTFILE = """set positional-arguments

stack := "docker compose -p example"
export PORT := env("PORT", "8080")

# List the commands.
default:
    @just --list

setup: deps
    cargo --version

[private]
deps:
    bun install

dev release="workshop": deps
    bun run dev

web owner:
    python3 -m tools.ci.web_lint "$1"

_hidden:
    true
"""
SHORTCUTS = """# CI

### Local shortcuts

```sh
just setup
just dev filament
just web printers
```

### After the list
"""


class Docs(unittest.TestCase):
    def problems(self, **files: str) -> list[tuple[str, int, str]]:
        """Check a small repository: a justfile, the list of shortcuts, two packages and the given files."""
        tree = {
            "justfile": JUSTFILE,
            "docs/development/ci.md": SHORTCUTS,
            "package.json": json.dumps({"name": "root", "scripts": {"check": "biome", "build": "vite"}}),
            "host/web/package.json": json.dumps({"name": "@example/host", "scripts": {"dev": "vite"}}),
            "tools/ci/web_lint.py": "",
            "tools/e2e/__main__.py": "",
            **files,
        }
        with TemporaryDirectory() as directory:
            root = Path(directory)
            for path, text in tree.items():
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).write_text(text)
            return [(p.path, p.line, p.message) for p in check(root, list(tree))]

    def test_links_to_tracked_files_folders_and_headings_pass(self) -> None:
        guide = (
            "# Guide\n\n## Set up `just`, twice!\n\n## Repeat\n\n## Repeat\n\n"
            '<a id="pinned"></a>\n'
            "[file](../README.md) [folder](../tools/ci/) [code](../tools/ci/web_lint.py#L3)\n"
            "[here](#set-up-just-twice) [second](#repeat-1) [anchor](#pinned) [top](../README.md#read-me)\n"
            "[web](https://example.com/missing) [mail](mailto:someone@example.com) [encoded](my%20notes.md)\n\n"
            "[later]: ../README.md#read-me\n"
        )
        files = {"docs/guide.md": guide, "README.md": "# Read me\n", "docs/my notes.md": ""}
        self.assertEqual(self.problems(**files), [])

    def test_a_link_to_a_missing_file_heading_or_place_outside_the_repository_is_reported_with_its_line(self) -> None:
        guide = (
            "# Guide\n"
            "[gone](missing.md)\n"
            "[renamed](../README.md#old-heading) and [local](#nowhere)\n"
            "[outside](../../elsewhere.md)\n"
            "\n"
            "[later]: missing.md\n"
        )
        self.assertEqual(
            self.problems(**{"docs/guide.md": guide, "README.md": "# Read me\n"}),
            [
                ("docs/guide.md", 2, "link to a missing file: missing.md"),
                ("docs/guide.md", 3, "link to a missing heading: ../README.md#old-heading"),
                ("docs/guide.md", 3, "link to a missing heading: #nowhere"),
                ("docs/guide.md", 4, "link leaves the repository: ../../elsewhere.md"),
                ("docs/guide.md", 6, "link to a missing file: missing.md"),
            ],
        )

    def test_links_and_headings_inside_code_are_examples_not_links(self) -> None:
        guide = "# Guide\n\nWrite `[text](missing.md)`.\n\n```md\n# Not a heading\n[text](missing.md)\n```\n"
        self.assertEqual(self.problems(**{"docs/guide.md": guide}), [])
        self.assertEqual(
            self.problems(**{"docs/guide.md": guide + "[up](#not-a-heading)\n"}),
            [("docs/guide.md", 9, "link to a missing heading: #not-a-heading")],
        )

    def test_commands_in_code_must_name_a_recipe_script_or_module(self) -> None:
        guide = (
            "Run `just setup`, `just dev filament` or `bun run check`, then:\n"
            "\n"
            "```sh\n"
            "bun run --cwd host/web dev\n"
            "bun run --filter @example/host dev\n"
            "python3 -B -m tools.ci.web_lint printers\n"
            "python3 -m tools.e2e composed\n"
            "```\n"
        )
        self.assertEqual(self.problems(**{"docs/guide.md": guide}), [])
        broken = (
            "`just deploy` and `bun run dev`\n"
            "```sh\n"
            "bun run --cwd host/web check\n"
            "bun run --cwd site build\n"
            "bun run --filter @example/missing dev\n"
            "python3 -m tools.ci.missing\n"
            "```\n"
        )
        self.assertEqual(
            self.problems(**{"docs/guide.md": broken}),
            [
                ("docs/guide.md", 1, "`just deploy` is not a recipe in the justfile"),
                ("docs/guide.md", 1, "`bun run dev` is not a script in package.json"),
                ("docs/guide.md", 3, "`bun run check` is not a script in host/web/package.json"),
                ("docs/guide.md", 4, "`bun run` names an unknown package: site"),
                ("docs/guide.md", 5, "`bun run` names an unknown package: @example/missing"),
                ("docs/guide.md", 6, "`python3 -m tools.ci.missing` is not a module in this repository"),
            ],
        )

    def test_prose_placeholders_and_other_tools_are_not_commands(self) -> None:
        guide = (
            "We just deploy by hand, and bun run deploy is prose here.\n"
            "`bun run --cwd apps/<app>/web build`, `bun run --filter './apps/*/web' build`\n"
            "`python3 -m tools.<area>.<name>`, `python3 -m unittest`, `mise exec just@1.59.0 -- just`\n"
        )
        self.assertEqual(self.problems(**{"docs/guide.md": guide}), [])

    def test_every_recipe_a_person_can_run_must_be_in_the_list_of_shortcuts(self) -> None:
        justfile = JUSTFILE + "\nbench *args:\n    true\n\n[private]\nhelper:\n    true\n"
        self.assertEqual(
            self.problems(justfile=justfile),
            [("docs/development/ci.md", 4, "`just bench` is not listed under 'Local shortcuts'")],
        )
        elsewhere = SHORTCUTS + "\n`just bench` is described after the list.\n"
        self.assertEqual(len(self.problems(justfile=justfile, **{"docs/development/ci.md": elsewhere})), 1)
        self.assertEqual(
            self.problems(**{"docs/development/ci.md": "# CI\n"}),
            [("docs/development/ci.md", 1, "the 'Local shortcuts' section that lists the justfile recipes is missing")],
        )

    def test_the_command_reads_tracked_files_and_prints_each_problem(self) -> None:
        with TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "justfile").write_text("default:\n    @just --list\n")
            (root / "docs/development").mkdir(parents=True)
            (root / "docs/development/ci.md").write_text("### Local shortcuts\n\nRun `just`.\n")
            (root / "untracked.md").write_text("[gone](missing.md)\n")
            tracked = "justfile\0docs/development/ci.md\0"
            with patch("tools.ci.docs.output", return_value=tracked) as listed:
                self.assertEqual(main([directory]), 0)
            listed.assert_called_once_with(["git", "ls-files", "-z"], cwd=root)
            with (
                patch("tools.ci.docs.output", return_value=tracked + "untracked.md\0"),
                redirect_stderr(io.StringIO()) as stderr,
            ):
                self.assertEqual(main([directory]), 1)
        self.assertEqual(stderr.getvalue(), "untracked.md:1: link to a missing file: missing.md\n")

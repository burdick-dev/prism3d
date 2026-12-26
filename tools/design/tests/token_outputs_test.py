import re
import unittest
from dataclasses import replace
from pathlib import Path

from tools.design.figma_tokens import Color, Size, TextStyle, Tokens
from tools.design.token_outputs import (
    CANVAS,
    DOCUMENT,
    EXPORT,
    MissingPlace,
    OutputError,
    UnknownFont,
    canvas,
    document,
    stylesheet,
)

TOKENS = Tokens(
    (
        Color("bg", "#f6f1e7", "#1f242c", "Page background"),
        Color("ink", "#23262d", "#eceef1", "Text"),
        Color("status/printing", "#1f6fb8", "#6ca8ee", "Printing"),
        Color("spectrum/red", "#e5484d", "#e5484d", "The logo | only"),
    ),
    (TextStyle("label", "Figtree", 600, 11, 14, 6, "UPPER", "Labels"),),
    (Size("space/2", 2, "Gap"), Size("radius/sm", 6, "Badge")),
)
CANVAS_TEXT = """:root {
  color-scheme: light;
  --bg: #000000;
  background: var(--bg);
}

:root[data-color-scheme="dark"] {
  color-scheme: dark;
  --bg: #000000;
}
"""
DOCUMENT_TEXT = """# Design tokens

<!-- tokens:color:start -->
old
<!-- tokens:color:end -->

Prose between the tables.

<!-- tokens:type:start -->
<!-- tokens:type:end -->

<!-- tokens:space:start -->
<!-- tokens:space:end -->

<!-- tokens:radius:start -->
<!-- tokens:radius:end -->
"""


def rules(css: str) -> dict[str, dict[str, str]]:
    """Each rule's declarations by property, as a browser would read them."""
    without_comments = re.sub(r"/\*.*?\*/", "", css, flags=re.DOTALL)
    found: dict[str, dict[str, str]] = {}
    for selector, body in re.findall(r"([^{}]+)\{([^}]*)\}", without_comments):
        declarations = (line.strip().rstrip(";").split(": ", 1) for line in body.strip().splitlines() if line.strip())
        found[selector.strip()] = dict(declarations)
    return found


def rows(markdown: str, place: str) -> list[list[str]]:
    """The cells of one generated table, without its heading rows."""
    table = markdown.split(f"<!-- tokens:{place}:start -->")[1].split(f"<!-- tokens:{place}:end -->", maxsplit=1)[0]
    lines = list(table.strip().splitlines()[2:])
    return [[cell.strip() for cell in re.split(r"(?<!\\)\|", line)[1:-1]] for line in lines]


class Stylesheet(unittest.TestCase):
    def test_light_holds_every_color_but_the_page_background_and_the_type_shorthands_in_rem(self) -> None:
        light = rules(stylesheet(TOKENS))[":root"]
        self.assertEqual(
            light,
            {
                "--ink": "#23262d",
                "--status-printing": "#1f6fb8",
                "--spectrum-red": "#e5484d",
                "--font": '"Figtree Variable", "Avenir Next", "Segoe UI", sans-serif',
                "--type-label": "600 0.6875rem / 0.875rem var(--font)",
                "--space-2": "0.125rem",
                "--radius-sm": "0.375rem",
            },
        )

    def test_dark_repeats_only_the_colors_that_differ(self) -> None:
        dark = rules(stylesheet(TOKENS))[':root[data-color-scheme="dark"]']
        self.assertEqual(dark, {"--ink": "#eceef1", "--status-printing": "#6ca8ee"})

    def test_a_face_without_a_stack_is_refused(self) -> None:
        serif = replace(TOKENS, text_styles=(TextStyle("label", "Lora", 600, 11, 14, 0, "ORIGINAL", "Labels"),))
        with self.assertRaises(OutputError) as raised:
            stylesheet(serif)
        self.assertEqual(raised.exception.problem, UnknownFont("Lora"))


class Canvas(unittest.TestCase):
    def test_the_page_background_is_set_in_each_mode_and_the_rest_is_kept(self) -> None:
        found = rules(canvas(TOKENS, CANVAS_TEXT))
        self.assertEqual(found[":root"], {"color-scheme": "light", "--bg": "#f6f1e7", "background": "var(--bg)"})
        self.assertEqual(found[':root[data-color-scheme="dark"]'], {"color-scheme": "dark", "--bg": "#1f242c"})

    def test_a_canvas_without_a_mode_rule_or_tokens_without_the_background_are_refused(self) -> None:
        light_only = CANVAS_TEXT.split("\n\n", maxsplit=1)[0] + "\n"
        cases = [
            (TOKENS, light_only, MissingPlace(CANVAS, ':root[data-color-scheme="dark"]')),
            (replace(TOKENS, colors=TOKENS.colors[1:]), CANVAS_TEXT, MissingPlace(EXPORT, "bg")),
        ]
        for tokens, text, problem in cases:
            with self.subTest(problem=problem), self.assertRaises(OutputError) as raised:
                canvas(tokens, text)
            self.assertEqual(raised.exception.problem, problem)


class Document(unittest.TestCase):
    def test_the_tables_list_every_token_with_same_where_dark_does_not_differ(self) -> None:
        text = document(TOKENS, DOCUMENT_TEXT)
        self.assertEqual(
            rows(text, "color"),
            [
                ["`--bg`", "`#f6f1e7`", "`#1f242c`", "Page background"],
                ["`--ink`", "`#23262d`", "`#eceef1`", "Text"],
                ["`--status-printing`", "`#1f6fb8`", "`#6ca8ee`", "Printing"],
                ["`--spectrum-red`", "`#e5484d`", "same", "The logo \\| only"],
            ],
        )
        self.assertEqual(rows(text, "type"), [["`--type-label`", "600", "11 / 14", "Labels"]])

    def test_prose_outside_the_markers_is_kept_and_generating_twice_changes_nothing(self) -> None:
        once = document(TOKENS, DOCUMENT_TEXT)
        self.assertEqual(
            once.split("<!-- tokens:color:end -->")[1].split("<!-- tokens:type:start -->")[0].strip(),
            "Prose between the tables.",
        )
        self.assertEqual(document(TOKENS, once), once)

    def test_a_document_without_a_marker_is_refused(self) -> None:
        with self.assertRaises(OutputError) as raised:
            document(TOKENS, "# Design tokens\n")
        self.assertEqual(raised.exception.problem, MissingPlace(DOCUMENT, "color"))


class Paths(unittest.TestCase):
    def test_the_generated_files_are_the_stylesheet_the_canvas_and_the_document(self) -> None:
        self.assertEqual(
            (EXPORT, CANVAS, DOCUMENT),
            (
                Path("shared/web/figma-tokens.json"),
                Path("shared/web/appearance-canvas.css"),
                Path("docs/design/tokens.md"),
            ),
        )

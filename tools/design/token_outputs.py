"""Render the token stylesheet, the page background and the tables in tokens.md from the tokens."""

import re
from collections.abc import Callable, Iterable
from dataclasses import dataclass
from pathlib import Path

from tools.design.figma_tokens import SIZE_GROUPS, Color, Size, TextStyle, Tokens

EXPORT = Path("shared/web/figma-tokens.json")
STYLESHEET = Path("shared/web/foundation-tokens.css")
CANVAS = Path("shared/web/appearance-canvas.css")
DOCUMENT = Path("docs/design/tokens.md")
# The Host inlines the canvas stylesheet before the bundles load, so the page background lives there.
CANVAS_COLOR = "bg"
UTF8 = "utf-8"
# Figma names the face. The stack behind it is the web's.
FONT_STACKS = {"Figtree": '"Figtree Variable", "Avenir Next", "Segoe UI", sans-serif'}
ROOT_FONT_SIZE = 16
HEADER = """/* Generated from shared/web/figma-tokens.json by `python3 -m tools.design.tokens generate`. Do not edit.
   docs/design/tokens.md lists each token and what it is for. The page background is in
   shared/web/appearance-canvas.css. */
"""
DARK_COMMENT = "/* The foundations' Dark mode. A token that is the same in both modes is not repeated. */\n"


@dataclass(frozen=True)
class UnknownFont:
    """A text style uses a face the stylesheet has no stack for."""

    family: str


@dataclass(frozen=True)
class MissingPlace:
    """A file has lost the place its generated part goes."""

    path: Path
    place: str


class OutputError(Exception):
    def __init__(self, problem: UnknownFont | MissingPlace) -> None:
        super().__init__(str(problem))
        self.problem = problem


def css_name(name: str) -> str:
    return "--" + name.replace("/", "-")


def _rem(pixels: float) -> str:
    return f"{pixels / ROOT_FONT_SIZE:.4f}".rstrip("0").rstrip(".") + "rem"


def _grouped(colors: Iterable[Color], value: Callable[[Color], str]) -> list[str]:
    """One declaration per color, with a blank line where Figma's group changes."""
    lines: list[str] = []
    previous: str | None = None
    for color in colors:
        group = color.name.rpartition("/")[0]
        if previous is not None and group != previous:
            lines.append("")
        lines.append(f"  {css_name(color.name)}: {value(color)};")
        previous = group
    return lines


def _type_lines(styles: tuple[TextStyle, ...]) -> list[str]:
    families = {style.family for style in styles}
    if len(families) != 1 or not families <= FONT_STACKS.keys():
        raise OutputError(UnknownFont(", ".join(sorted(families))))
    lines = [f"  --font: {FONT_STACKS[families.pop()]};"]
    lines += [
        f"  --type-{style.name}: {style.weight} {_rem(style.size)} / {_rem(style.line_height)} var(--font);"
        for style in styles
    ]
    return lines


def _length(size: Size) -> str:
    # A pill needs fully rounded ends even when the reader reduces the default font size.
    return f"{size.pixels}px" if size.name == "radius/pill" else _rem(size.pixels)


def stylesheet(tokens: Tokens) -> str:
    colors = [color for color in tokens.colors if color.name != CANVAS_COLOR]
    light = [*_grouped(colors, lambda color: color.light), "", *_type_lines(tokens.text_styles)]
    for group in SIZE_GROUPS:
        light.append("")
        light.extend(f"  {css_name(size.name)}: {_length(size)};" for size in tokens.scale(group))
    dark = _grouped((color for color in colors if color.dark != color.light), lambda color: color.dark)
    blocks = [
        HEADER + ":root {\n" + "\n".join(light) + "\n}\n",
        DARK_COMMENT + ':root[data-color-scheme="dark"] {\n' + "\n".join(dark) + "\n}\n",
    ]
    return "\n".join(blocks)


def canvas(tokens: Tokens, current: str) -> str:
    """Set the page background in each mode's rule, leaving the rest of the canvas stylesheet alone."""
    color = next((color for color in tokens.colors if color.name == CANVAS_COLOR), None)
    if color is None:
        raise OutputError(MissingPlace(EXPORT, CANVAS_COLOR))
    text = current
    for selector, value in ((":root", color.light), (':root[data-color-scheme="dark"]', color.dark)):
        pattern = re.compile(rf"(^{re.escape(selector)} \{{[^}}]*?{css_name(CANVAS_COLOR)}: )[^;]+(;)", re.MULTILINE)
        text, count = pattern.subn(rf"\g<1>{value}\g<2>", text)
        if count != 1:
            raise OutputError(MissingPlace(CANVAS, selector))
    return text


def _cell(text: str) -> str:
    return text.replace("|", "\\|")


def color_table(tokens: Tokens) -> str:
    rows = ["| Token | Light | Dark | Use |", "| --- | --- | --- | --- |"]
    for color in tokens.colors:
        dark = "same" if color.dark == color.light else f"`{color.dark}`"
        rows.append(f"| `{css_name(color.name)}` | `{color.light}` | {dark} | {_cell(color.use)} |")
    return "\n".join(rows)


def _plain(value: float) -> str:
    return f"{value:g}"


def type_table(tokens: Tokens) -> str:
    rows = ["| Token | Weight | Size / line | Use |", "| --- | --- | --- | --- |"]
    for style in tokens.text_styles:
        size = f"{_plain(style.size)} / {_plain(style.line_height)}"
        rows.append(f"| `--type-{style.name}` | {style.weight} | {size} | {_cell(style.use)} |")
    return "\n".join(rows)


def size_table(sizes: tuple[Size, ...]) -> str:
    rows = ["| Token | Figma (px) | CSS | Use |", "| --- | --- | --- | --- |"]
    for size in sizes:
        rows.append(f"| `{css_name(size.name)}` | {size.pixels} | `{_length(size)}` | {_cell(size.use)} |")
    return "\n".join(rows)


def document(tokens: Tokens, current: str) -> str:
    """Replace the tables between their markers, leaving the prose alone."""
    text = current
    tables = {"color": color_table(tokens), "type": type_table(tokens)}
    tables.update({group: size_table(tokens.scale(group)) for group in SIZE_GROUPS})
    for place, table in tables.items():
        start, end = f"<!-- tokens:{place}:start -->", f"<!-- tokens:{place}:end -->"
        before, found, rest = text.partition(start)
        _old, closed, after = rest.partition(end)
        if not found or not closed or start in after:
            raise OutputError(MissingPlace(DOCUMENT, place))
        text = f"{before}{start}\n\n{table}\n\n{end}{after}"
    return text


def outputs(root: Path, tokens: Tokens) -> dict[Path, str]:
    """Every generated file's path and the text it should hold."""
    return {
        STYLESHEET: stylesheet(tokens),
        CANVAS: canvas(tokens, (root / CANVAS).read_text(encoding=UTF8)),
        DOCUMENT: document(tokens, (root / DOCUMENT).read_text(encoding=UTF8)),
    }

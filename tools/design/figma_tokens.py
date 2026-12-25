"""Read a Figma dump of the Color collection and text styles, and keep it as the committed token file."""

import html
import json
import re
from collections.abc import Mapping
from dataclasses import dataclass
from enum import Enum
from typing import Any

MODES = ("Light", "Dark")
WEIGHTS = {"Regular": 400, "Medium": 500, "SemiBold": 600, "Bold": 700}
NAME = re.compile(r"[a-z0-9]+(?:-[a-z0-9]+)*(?:/[a-z0-9]+(?:-[a-z0-9]+)*)?")
MODES_KEY = "app.prism3d.modes"
CASE_KEY = "app.prism3d.textCase"
DESCRIPTION = (
    "Exported from the Prism3D design file. Do not edit by hand: docs/design/figma-export.md says how to refresh it."
)


class Kind(Enum):
    """What the export holds that the token file cannot."""

    MODES = "the Color collection's modes are not Light and Dark"
    NAME = "the name is not lowercase words joined by hyphens, with at most one group"
    DUPLICATE = "two entries share this name or its CSS property, or a token shares a group's name"
    RESERVED = "the name is font or starts with type-, which the type tokens use"
    NOT_A_COLOR = "the variable is not a plain color"
    TRANSLUCENT = "the color is not opaque"
    WEIGHT = "the font style has no known weight"
    UNIT = "line height must be in pixels and letter spacing in percent"


@dataclass(frozen=True)
class Problem:
    kind: Kind
    subject: str


@dataclass(frozen=True)
class Color:
    """One color variable. The name keeps Figma's group, as in `status/printing`."""

    name: str
    light: str
    dark: str
    use: str


@dataclass(frozen=True)
class TextStyle:
    """One text style, in pixels as Figma gives it. Letter spacing is a percentage of the size."""

    name: str
    family: str
    weight: int
    size: float
    line_height: float
    letter_spacing: float
    text_case: str
    use: str


@dataclass(frozen=True)
class Tokens:
    colors: tuple[Color, ...]
    text_styles: tuple[TextStyle, ...]


class TokenFormatError(Exception):
    """The file is not a Figma dump or a token file this tool wrote."""


def _hex(value: object) -> str | Kind:
    """A mode's value is [red, green, blue, alpha], with the channels as 0 to 255."""
    if not isinstance(value, list) or len(value) != 4:
        return Kind.NOT_A_COLOR
    if value[3] != 1:
        return Kind.TRANSLUCENT
    return "#" + "".join(f"{channel:02x}" for channel in value[:3])


def _use(description: str) -> str:
    """Figma escapes an apostrophe as an entity and allows line breaks. A use is one line of text."""
    return " ".join(html.unescape(description).split())


def _color(variable: Mapping[str, Any]) -> Color | Problem:
    name = variable["name"]
    if variable["type"] != "COLOR":
        return Problem(Kind.NOT_A_COLOR, name)
    light, dark = (_hex(variable["values"].get(mode)) for mode in MODES)
    for value in (light, dark):
        if isinstance(value, Kind):
            return Problem(value, name)
    assert isinstance(light, str) and isinstance(dark, str)
    return Color(name, light, dark, _use(variable["description"]))


def _text_style(style: Mapping[str, Any]) -> TextStyle | Problem:
    name = style["name"].lower().replace(" ", "-")
    if style["style"] not in WEIGHTS:
        return Problem(Kind.WEIGHT, name)
    if style["lineHeight"]["unit"] != "PIXELS" or style["letterSpacing"]["unit"] != "PERCENT":
        return Problem(Kind.UNIT, name)
    return TextStyle(
        name,
        style["family"],
        WEIGHTS[style["style"]],
        style["size"],
        style["lineHeight"]["value"],
        style["letterSpacing"]["value"],
        style["textCase"],
        _use(style["description"]),
    )


def _flat(name: str) -> str:
    """The name as a custom property spells it: `status/printing` and `status-printing` are one."""
    return name.replace("/", "-")


def _misnamed(names: list[str], *, grouped: bool) -> list[Problem]:
    return [Problem(Kind.NAME, name) for name in names if not NAME.fullmatch(name) or ("/" in name and not grouped)]


def _duplicates(names: list[str]) -> list[Problem]:
    groups = {name.partition("/")[0] for name in names if "/" in name}
    earlier = [{_flat(other) for other in names[:index]} for index in range(len(names))]
    return [
        Problem(Kind.DUPLICATE, name)
        for name, seen in zip(names, earlier, strict=True)
        if _flat(name) in seen or name in groups
    ]


def _reserved(names: list[str]) -> list[Problem]:
    return [Problem(Kind.RESERVED, name) for name in names if _flat(name) == "font" or _flat(name).startswith("type-")]


def _name_problems(names: list[str], *, grouped: bool) -> list[Problem]:
    """Colors may have one group and must not take a type token's property. Text styles have no group."""
    reserved = _reserved(names) if grouped else []
    return [*_misnamed(names, grouped=grouped), *_duplicates(names), *reserved]


def from_export(export: object) -> tuple[Tokens, list[Problem]]:
    """Turn what the Figma script returned into tokens, with every reason it cannot be used."""
    try:
        assert isinstance(export, Mapping)
        problems = [] if tuple(export["modes"]) == MODES else [Problem(Kind.MODES, export["collection"])]
        colors = [_color(variable) for variable in export["variables"]]
        styles = [_text_style(style) for style in export["textStyles"]]
    except (AssertionError, KeyError, TypeError, AttributeError) as error:
        raise TokenFormatError(f"not a Figma token dump: {error!r}") from error
    problems += [entry for entry in (*colors, *styles) if isinstance(entry, Problem)]
    kept_colors = tuple(entry for entry in colors if isinstance(entry, Color))
    kept_styles = tuple(entry for entry in styles if isinstance(entry, TextStyle))
    problems += _name_problems([color.name for color in kept_colors], grouped=True)
    problems += _name_problems([style.name for style in kept_styles], grouped=False)
    return Tokens(kept_colors, kept_styles), problems


def _number(value: float) -> int | float:
    return int(value) if float(value).is_integer() else value


def _color_token(color: Color) -> dict[str, object]:
    return {"$value": color.light, "$description": color.use, "$extensions": {MODES_KEY: {"Dark": color.dark}}}


def _type_token(style: TextStyle) -> dict[str, object]:
    return {
        "$value": {
            "fontFamily": style.family,
            "fontWeight": style.weight,
            "fontSize": {"value": _number(style.size), "unit": "px"},
            "lineHeight": {"value": _number(style.line_height), "unit": "px"},
            "letterSpacing": {"value": _number(style.letter_spacing), "unit": "%"},
        },
        "$description": style.use,
        "$extensions": {CASE_KEY: style.text_case},
    }


def to_text(tokens: Tokens) -> str:
    """The committed token file: design-tokens JSON, one entry per token, in Figma's order."""
    colors: dict[str, Any] = {"$type": "color"}
    for color in tokens.colors:
        group, _, leaf = color.name.rpartition("/")
        (colors.setdefault(group, {}) if group else colors)[leaf] = _color_token(color)
    styles: dict[str, object] = {"$type": "typography"}
    styles.update({style.name: _type_token(style) for style in tokens.text_styles})
    document = {"$description": DESCRIPTION, "color": colors, "type": styles}
    return json.dumps(document, indent=2, ensure_ascii=False) + "\n"


def _colors(group: Mapping[str, Any], prefix: str = "") -> list[Color]:
    colors: list[Color] = []
    for key, entry in group.items():
        if key.startswith("$"):
            continue
        if "$value" in entry:
            dark = entry["$extensions"][MODES_KEY]["Dark"]
            colors.append(Color(prefix + key, entry["$value"], dark, entry["$description"]))
        else:
            colors.extend(_colors(entry, f"{prefix}{key}/"))
    return colors


def _style(name: str, entry: Mapping[str, Any]) -> TextStyle:
    value = entry["$value"]
    return TextStyle(
        name,
        value["fontFamily"],
        value["fontWeight"],
        value["fontSize"]["value"],
        value["lineHeight"]["value"],
        value["letterSpacing"]["value"],
        entry["$extensions"][CASE_KEY],
        entry["$description"],
    )


def from_text(text: str) -> Tokens:
    """Read the committed token file."""
    try:
        document = json.loads(text)
        styles = [_style(name, entry) for name, entry in document["type"].items() if not name.startswith("$")]
        return Tokens(tuple(_colors(document["color"])), tuple(styles))
    except (ValueError, KeyError, TypeError, AttributeError) as error:
        raise TokenFormatError(f"not a token file: {error!r}") from error

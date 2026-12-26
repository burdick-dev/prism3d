"""Read the Color and Size collections and text styles, and keep them as the committed token file."""

import html
import json
import re
from collections.abc import Mapping
from dataclasses import dataclass
from enum import Enum
from typing import Any

MODES = ("Light", "Dark")
SIZE_GROUPS = ("space", "radius")
# Figma's JavaScript export cannot represent larger integers exactly.
MAX_SAFE_INTEGER = 2**53 - 1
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
    RESERVED = "the name is font or uses a type-, space- or radius- property"
    SIZE_COLLECTION = "expected the Size collection with one Value mode"
    SIZE_GROUP = "the Size collection is missing this group"
    SIZE_NAME = "expected space/<pixel value> or radius/<name>"
    NOT_A_SIZE = "expected a positive whole number of pixels in Value"
    SIZE_USE = "the size needs a description"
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
class Size:
    name: str
    pixels: int
    use: str


@dataclass(frozen=True)
class Tokens:
    colors: tuple[Color, ...]
    text_styles: tuple[TextStyle, ...]
    sizes: tuple[Size, ...]

    def scale(self, group: str) -> tuple[Size, ...]:
        return tuple(size for size in self.sizes if size.name.startswith(group + "/"))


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
    prefixes = ("type-", "space-", "radius-")
    return [Problem(Kind.RESERVED, name) for name in names if _flat(name) == "font" or _flat(name).startswith(prefixes)]


def _name_problems(names: list[str], *, grouped: bool) -> list[Problem]:
    """Colors may have one group and must not take another token's property. Text styles have no group."""
    reserved = _reserved(names) if grouped else []
    return [*_misnamed(names, grouped=grouped), *_duplicates(names), *reserved]


def _pixels(value: object) -> int | None:
    if isinstance(value, float) and value.is_integer():
        value = int(value)
    if isinstance(value, bool) or not isinstance(value, int):
        return None
    return value if 0 < value <= MAX_SAFE_INTEGER else None


def _size(name: str, value: object, description: str) -> Size | Problem:
    pixels = _pixels(value)
    if pixels is None:
        return Problem(Kind.NOT_A_SIZE, name)
    if name != f"space/{pixels}" and not re.fullmatch(r"radius/[a-z]+(?:-[a-z0-9]+)*", name):
        return Problem(Kind.SIZE_NAME, name)
    if not description.strip():
        return Problem(Kind.SIZE_USE, name)
    return Size(name, pixels, description)


def _size_variable(variable: Mapping[str, Any]) -> Size | Problem:
    values = variable["values"]
    if variable["type"] != "FLOAT" or values.keys() != {"Value"}:
        return Problem(Kind.NOT_A_SIZE, variable["name"])
    return _size(variable["name"], values["Value"], _use(variable["description"]))


def _sizes(collection: Mapping[str, Any]) -> tuple[tuple[Size, ...], list[Problem]]:
    if collection["collection"] != "Size" or collection["modes"] != ["Value"]:
        return (), [Problem(Kind.SIZE_COLLECTION, collection["collection"])]
    entries = [_size_variable(variable) for variable in collection["variables"]]
    sizes = tuple(entry for entry in entries if isinstance(entry, Size))
    problems = [entry for entry in entries if isinstance(entry, Problem)]
    problems += _duplicates([size.name for size in sizes])
    groups = {entry["name"].partition("/")[0] for entry in collection["variables"]}
    problems += [Problem(Kind.SIZE_GROUP, group) for group in SIZE_GROUPS if group not in groups]
    return sizes, problems


def from_export(export: object) -> tuple[Tokens, list[Problem]]:
    """Turn what the Figma script returned into tokens, with every reason it cannot be used."""
    try:
        assert isinstance(export, Mapping)
        sizes, problems = _sizes(export["sizes"])
        if tuple(export["modes"]) != MODES:
            problems.append(Problem(Kind.MODES, export["collection"]))
        colors = [_color(variable) for variable in export["variables"]]
        styles = [_text_style(style) for style in export["textStyles"]]
    except (AssertionError, KeyError, TypeError, AttributeError) as error:
        raise TokenFormatError(f"not a Figma token dump: {error!r}") from error
    problems += [entry for entry in (*colors, *styles) if isinstance(entry, Problem)]
    kept_colors = tuple(entry for entry in colors if isinstance(entry, Color))
    kept_styles = tuple(entry for entry in styles if isinstance(entry, TextStyle))
    problems += _name_problems([color.name for color in kept_colors], grouped=True)
    problems += _name_problems([style.name for style in kept_styles], grouped=False)
    return Tokens(kept_colors, kept_styles, sizes), problems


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


def _dimensions(sizes: tuple[Size, ...]) -> dict[str, object]:
    group: dict[str, object] = {"$type": "dimension"}
    for size in sizes:
        group[size.name.partition("/")[2]] = {"$value": {"value": size.pixels, "unit": "px"}, "$description": size.use}
    return group


def to_text(tokens: Tokens) -> str:
    """The committed token file: design-tokens JSON, one entry per token, in Figma's order."""
    colors: dict[str, Any] = {"$type": "color"}
    for color in tokens.colors:
        group, _, leaf = color.name.rpartition("/")
        (colors.setdefault(group, {}) if group else colors)[leaf] = _color_token(color)
    styles: dict[str, object] = {"$type": "typography"}
    styles.update({style.name: _type_token(style) for style in tokens.text_styles})
    scales = {group: _dimensions(tokens.scale(group)) for group in SIZE_GROUPS}
    document = {"$description": DESCRIPTION, "color": colors, "type": styles, **scales}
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


def _dimension(name: str, entry: Mapping[str, Any]) -> Size:
    size = _size(name, entry["$value"]["value"], entry["$description"])
    if isinstance(size, Problem) or entry["$value"]["unit"] != "px":
        raise TokenFormatError(f"invalid dimension: {name}")
    return size


def _scale(group: str, entries: Mapping[str, Any]) -> list[Size]:
    if len(entries) < 2 or entries["$type"] != "dimension":
        raise TokenFormatError(f"invalid scale: {group}")
    return [_dimension(f"{group}/{key}", entry) for key, entry in entries.items() if key != "$type"]


def from_text(text: str) -> Tokens:
    """Read the committed token file."""
    try:
        document = json.loads(text)
        styles = [_style(name, entry) for name, entry in document["type"].items() if not name.startswith("$")]
        sizes = tuple(size for group in SIZE_GROUPS for size in _scale(group, document[group]))
        return Tokens(tuple(_colors(document["color"])), tuple(styles), sizes)
    except (ValueError, KeyError, TypeError, AttributeError) as error:
        raise TokenFormatError(f"not a token file: {error!r}") from error

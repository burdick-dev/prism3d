"""Count raw color, type, spacing and radius in production element styles."""

import re
from collections import Counter
from collections.abc import Iterator

from tools.ci.ratchet_css import Declaration, declarations, lit_styles
from tools.design.token_outputs import CANVAS, CANVAS_COLOR, STYLESHEET, css_name

RAW_COLOR = "raw-color"
RAW_TYPE = "raw-type"
RAW_SPACING = "raw-spacing"
RAW_RADIUS = "raw-radius"
WEB_STYLE = re.compile(r"(?:apps/[^/]+|host|shared)/web/.+\.(?:css|tsx?)")
FIXTURE = re.compile(r"/(?:__fixtures__|fixtures?)/|[./_-](?:fixtures?|test|spec)\.(?:css|tsx?)$")

# CSS Color 4 named colors. The special keywords transparent and currentColor are not fixed colors.
CSS_COLOR_NAMES = """
    aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue blueviolet brown burlywood
    cadetblue chartreuse chocolate coral cornflowerblue cornsilk crimson cyan darkblue darkcyan darkgoldenrod darkgray
    darkgreen darkgrey darkkhaki darkmagenta darkolivegreen darkorange darkorchid darkred darksalmon darkseagreen
    darkslateblue darkslategray darkslategrey darkturquoise darkviolet deeppink deepskyblue dimgray dimgrey dodgerblue
    firebrick floralwhite forestgreen fuchsia gainsboro ghostwhite gold goldenrod gray green greenyellow grey honeydew
    hotpink indianred indigo ivory khaki lavender lavenderblush lawngreen lemonchiffon lightblue lightcoral lightcyan
    lightgoldenrodyellow lightgray lightgreen lightgrey lightpink lightsalmon lightseagreen lightskyblue lightslategray
    lightslategrey lightsteelblue lightyellow lime limegreen linen magenta maroon mediumaquamarine
    mediumblue mediumorchid
    mediumpurple mediumseagreen mediumslateblue mediumspringgreen mediumturquoise mediumvioletred midnightblue mintcream
    mistyrose moccasin navajowhite navy oldlace olive olivedrab orange orangered orchid palegoldenrod palegreen
    paleturquoise palevioletred papayawhip peachpuff peru pink plum powderblue purple rebeccapurple red rosybrown
    royalblue saddlebrown salmon sandybrown seagreen seashell sienna silver skyblue slateblue slategray slategrey snow
    springgreen steelblue tan teal thistle tomato turquoise violet wheat white whitesmoke yellow yellowgreen
"""
NAMED_COLORS = frozenset(CSS_COLOR_NAMES.split())
COLOR_LITERAL = re.compile(
    r"#(?:[0-9a-f]{3,4}|[0-9a-f]{6}(?:[0-9a-f]{2})?)(?![\w-])"
    r"|(?<![\w-])(?:rgba?|hsla?|hwb|(?:ok)?l(?:ab|ch)|color|device-cmyk)\(",
    re.IGNORECASE,
)
# An identifier like 'red' can also be a grid line, animation name or font family.
COLOR_PROPERTY = re.compile(
    r"--.*|(?:.*-)?color|background(?:-image)?|border(?:-.*)?|outline|column-rule|(?:box|text)-shadow|"
    r"text-(?:decoration|emphasis)|(?:backdrop-)?filter|fill|stroke|mask(?:-image)?|-webkit-text-stroke"
)
IDENTIFIER = re.compile(r"[\w-]+\(?")
TYPE_PROPERTIES = {"font", "font-size", "font-weight", "line-height", "font-family"}
GLOBAL = {"inherit", "initial", "revert", "revert-layer", "unset"}
TYPE_TOKEN = re.compile(r"(?i:var)\(\s*--(?:type-[\w-]+|font)\s*\)")
WITH_FALLBACK = re.compile(r"(?i:var)\(\s*--[\w-]+\s*,\s*(.*)\)", re.DOTALL)
SPACING = re.compile(
    r"(?:padding|margin)(?:-(?:top|right|bottom|left|(?:block|inline)(?:-start|-end)?))?"
    r"|(?:grid-)?(?:row-|column-)?gap"
)
RADIUS = re.compile(r"border-(?:(?:top|bottom)-(?:left|right)-|(?:start|end)-(?:start|end)-)?radius")
# A dimension must not be part of a custom property name like --gap-2px. Count lengths,
# not percentages, unitless factors or angles in functions such as calc() and sin().
LENGTH = re.compile(
    r"(?<![\w.-])([+-]?(?:\d*\.)?\d+(?:e[+-]?\d+)?)"
    r"(?:px|cm|mm|q|in|pc|pt|r?(?:em|ex|cap|ch|ic|lh)|(?:[sld]?v|cq)(?:w|h|i|b|min|max))(?![\w-])",
    re.IGNORECASE,
)


def size_rule(name: str) -> str | None:
    if SPACING.fullmatch(name):
        return RAW_SPACING
    if RADIUS.fullmatch(name):
        return RAW_RADIUS
    return None


def raw_colors(name: str, value: str) -> int:
    """Look inside gradients, color-mix() and var() fallbacks, counting each raw input."""
    count = len(COLOR_LITERAL.findall(value))
    if COLOR_PROPERTY.fullmatch(name) or "gradient(" in value.lower():
        count += sum(word in NAMED_COLORS for word in IDENTIFIER.findall(value.lower()))
    return count


def raw_type(value: str) -> bool:
    """An alias may fall back to a type token, but a literal fallback is still a deviation."""
    value = re.sub(r"!\s*important\s*$", "", value, flags=re.IGNORECASE).strip()
    while fallback := WITH_FALLBACK.fullmatch(value):
        value = fallback[1].strip()
    return bool(value) and value.lower() not in GLOBAL and not TYPE_TOKEN.fullmatch(value)


def handwritten_styles(path: str, text: str) -> Iterator[Declaration]:
    """The token generator owns the foundation sheet and only --bg on the canvas."""
    if path == STYLESHEET.as_posix():
        return
    if path.endswith(".css"):
        for declaration in declarations(text):
            if path != CANVAS.as_posix() or declaration.property != css_name(CANVAS_COLOR):
                yield declaration
    elif "css" in text:
        for css in lit_styles(text):
            yield from declarations(css)


def _declaration_counts(declaration: Declaration) -> Counter[str]:
    name, value = declaration.property.lower(), declaration.value
    counts = Counter({RAW_COLOR: raw_colors(name, value)})
    if name in TYPE_PROPERTIES:
        counts[RAW_TYPE] = int(raw_type(value))
    if rule := size_rule(name):
        counts[rule] = sum(float(number) != 0 for number in LENGTH.findall(value))
    if declaration.exception:
        del counts[declaration.exception]
    return counts


def style_counts(path: str, text: str) -> Counter[str]:
    """Count each raw color, length and fixed type declaration separately."""
    counts: Counter[str] = Counter()
    if not WEB_STYLE.fullmatch(path) or FIXTURE.search(path):
        return counts
    for declaration in handwritten_styles(path, text):
        counts.update(_declaration_counts(declaration))
    return counts

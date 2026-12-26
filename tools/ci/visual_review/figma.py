"""Match computed CSS transitions to the tested export diff."""

import re
from dataclasses import dataclass, replace

from tools.ci.visual_review.rules import Change, Finding, Reason
from tools.design.figma_tokens import Tokens

SPACING = ("padding", "margin", "gap")


def rgb(value: str) -> str:
    if not re.fullmatch("#[0-9a-fA-F]{6}", value):
        raise ValueError
    return f"rgb{tuple(bytes.fromhex(value[1:]))}"


def values(tokens: Tokens, dark: bool) -> dict[str, dict[str, str]]:
    colors = {t.name: rgb(t.dark if dark else t.light) for t in tokens.colors}
    styles = tokens.text_styles
    spaces = {s.name: f"{s.pixels}px" for s in tokens.scale("space")}
    return {
        **dict.fromkeys(SPACING, spaces),
        "border-radius": {s.name: f"{s.pixels}px" for s in tokens.scale("radius")},
        "color": colors,
        "background-color": colors,
        "border-color": colors,
        "font-size": {s.name: f"{s.size:g}px" for s in styles},
        "line-height": {s.name: f"{s.line_height:g}px" for s in styles},
        "font-weight": {s.name: f"{s.weight:g}" for s in styles},
    }


def sides(value: str) -> tuple[str, ...]:
    """Expand ordinary four-side/corner shorthands. A two-axis gap repeats its pair."""
    match value.split():
        case [a]:
            return (a,) * 4
        case [a, b]:
            return (a, b, a, b)
        case [a, b, c]:
            return (a, b, c, b)
        case _:
            return tuple(value.split())


def transitions(change: Change) -> list[Change]:
    if change.name not in (*SPACING, "border-radius"):
        return [change]
    if "/" in change.before or "/" in change.after:
        return []
    before, after = sides(change.before), sides(change.after)
    if len(before) != 4 or len(after) != 4:
        return []  # No guess for elliptical corners or compound expressions.
    pairs = dict.fromkeys(zip(before, after, strict=True))
    return [replace(change, before=a, after=b) for a, b in pairs if a != b]


def spacing_replacement(change: Change, old: dict[str, str], new: dict[str, str]) -> Finding | None:
    """Space names include their pixel size. Only pair an unambiguous one-for-one replacement."""
    removed, added = old.keys() - new.keys(), new.keys() - old.keys()
    if len(removed) == len(added) == 1:
        first, second = removed.pop(), added.pop()
        if (old[first], new[second]) == (change.before, change.after):
            return Finding(change, Reason.FIGMA, f"{first} to {second}")
    return None


@dataclass(frozen=True)
class TokenDiff:
    before: Tokens
    after: Tokens

    def match(self, change: Change) -> Finding | None:
        dark = change.profile == "phone-dark"
        old = values(self.before, dark).get(change.name, {})
        new = values(self.after, dark).get(change.name, {})
        match = spacing_replacement if change.name in SPACING else self.single
        matches = [match(part, old, new) for part in transitions(change)]
        return combine(change, matches)

    @staticmethod
    def single(change: Change, old: dict[str, str], new: dict[str, str]) -> Finding | None:
        candidates = [key for key, value in old.items() if value == change.before]
        moved = {key: new[key] for key in candidates if key in new and new[key] != change.before}
        for key, expected in moved.items():
            if expected == change.after:
                return Finding(change, Reason.FIGMA, key)
        # A shared old value doesn't identify the token that supplied it.
        if len(candidates) == 1 and moved:
            return Finding(change, Reason.CONTRADICTION, f"{candidates[0]} expects {moved[candidates[0]]}")
        return None


def combine(change: Change, matches: list[Finding | None]) -> Finding | None:
    for item in matches:
        if item and item.reason is Reason.CONTRADICTION:
            return replace(item, change=change)
    if not matches or None in matches:
        return None
    return Finding(change, Reason.FIGMA, ", ".join(item.evidence for item in matches if item))

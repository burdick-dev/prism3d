"""Match a change of computed value to the same named token on both sides."""

import re
from dataclasses import dataclass

from tools.ci.visual_review.rules import Change, Finding, Reason
from tools.design.figma_tokens import Tokens


def rgb(value: str) -> str:
    if not re.fullmatch("#[0-9a-fA-F]{6}", value):
        raise ValueError
    return f"rgb{tuple(bytes.fromhex(value[1:]))}"


def values(tokens: Tokens, dark: bool) -> dict[str, dict[str, str]]:
    colors = {t.name: rgb(t.dark if dark else t.light) for t in tokens.colors}
    styles = tokens.text_styles
    return {
        "color": colors,
        "background-color": colors,
        "border-color": colors,
        "font-size": {s.name: f"{s.size:g}px" for s in styles},
        "line-height": {s.name: f"{s.line_height:g}px" for s in styles},
        "font-weight": {s.name: f"{s.weight:g}" for s in styles},
    }


@dataclass(frozen=True)
class TokenDiff:
    before: Tokens
    after: Tokens

    def match(self, change: Change) -> Finding | None:
        dark = change.profile == "phone-dark"
        old = values(self.before, dark).get(change.name, {})
        new = values(self.after, dark).get(change.name, {})
        candidates = [key for key, value in old.items() if value == change.before]
        moved = {key: new[key] for key in candidates if key in new and new[key] != change.before}
        for key, expected in moved.items():
            if expected == change.after:
                return Finding(change, Reason.FIGMA, key)
        # A shared old value doesn't identify the token that supplied it.
        if len(candidates) == 1 and moved:
            return Finding(change, Reason.CONTRADICTION, f"{candidates[0]} expects {moved[candidates[0]]}")
        return None

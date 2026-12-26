"""Import the read-only Figma component dump, or validate the committed spec offline."""

import argparse
import json
import math
import re
import sys
from collections.abc import Sequence
from enum import Enum
from pathlib import Path
from typing import Any

from tools.design.figma_tokens import TokenFormatError, Tokens, from_text
from tools.design.token_outputs import EXPORT
from tools.process import ROOT, ToolError, output

SPEC = Path("shared/web/figma-components.json")
COMPONENT_BUDGET = "e2e/apps/figma/ratchet.txt"
VARIANT = re.compile(r"[\w-]+=[\w-]+(?:, [\w-]+=[\w-]+)*")


class Problem(Enum):
    SHAPE = "missing or unexpected fields"
    DUPLICATE = "duplicate name or variant"
    SIZE = "expected nonnegative pixels or a bound Size variable"
    TOKEN = "unknown Color variable or text style"
    VARIANT = "expected variant properties"
    GROWTH = "new component differences cannot be budgeted"


class InvalidSpecError(Exception):
    def __init__(self, problem: Problem, subject: str) -> None:
        self.problem = problem
        self.subject = subject
        super().__init__(f"{subject}: {problem.value}")


def unique(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result = dict(pairs)
    if len(result) != len(pairs):
        raise InvalidSpecError(Problem.DUPLICATE, str(list(result)))
    return result


def record(value: object, subject: str) -> dict[str, Any]:
    if not isinstance(value, dict) or not value:
        raise InvalidSpecError(Problem.SHAPE, subject)
    if not all(key.strip() for key in value):
        raise InvalidSpecError(Problem.SHAPE, subject)
    return value


def pixels(value: object, subject: str) -> None:
    if not isinstance(value, int | float):
        raise InvalidSpecError(Problem.SIZE, subject)
    if isinstance(value, bool) or not (0 <= value < math.inf):
        raise InvalidSpecError(Problem.SIZE, subject)


def length(value: object, sizes: dict[str, Any], prefix: str, subject: str) -> None:
    if isinstance(value, str) and value.startswith(prefix) and value in sizes:
        return
    pixels(value, subject)


def box(part: dict[str, Any], sizes: dict[str, Any], subject: str) -> None:
    for axis in ("width", "height"):
        if part.get(axis) not in ("FILL", "HUG"):
            pixels(part.get(axis), f"{subject}.{axis}")
    if "radius" in part:
        length(part["radius"], sizes, "radius/", f"{subject}.radius")
    if "padding" in part:
        spacing(part, sizes, subject)


def spacing(part: dict[str, Any], sizes: dict[str, Any], subject: str) -> None:
    padding = part["padding"]
    if not isinstance(padding, list) or len(padding) != 4:
        raise InvalidSpecError(Problem.SHAPE, f"{subject}.padding")
    for value in padding:
        length(value, sizes, "space/", f"{subject}.padding")
    length(part.get("gap"), sizes, "space/", f"{subject}.gap")


def fields_for(part: dict[str, Any]) -> set[str]:
    if "text" in part:
        return {"text", "fill"}
    if "outline" in part:
        return {"stroke", "outline", "offset"}
    fields = {"fill", "stroke", "width", "height"}
    fields |= part.keys() & {"radius"}
    if "padding" in part:
        fields |= {"padding", "gap", "radius"}
    return fields


def check_tokens(part: dict[str, Any], tokens: Tokens, subject: str) -> None:
    colors = {color.name for color in tokens.colors}
    for key in ("fill", "stroke"):
        if part.get(key) not in [None, *colors]:
            raise InvalidSpecError(Problem.TOKEN, f"{subject}.{key}: {part[key]}")
    name = part.get("text")
    if name is None:
        return
    styles = {style.name for style in tokens.text_styles}
    if not isinstance(name, str) or name.lower().replace(" ", "-") not in styles:
        raise InvalidSpecError(Problem.TOKEN, f"{subject}.text: {name}")


def check_part(part: dict[str, Any], sizes: dict[str, Any], tokens: Tokens, where: str) -> None:
    if fields_for(part) != part.keys():
        raise InvalidSpecError(Problem.SHAPE, where)
    check_tokens(part, tokens, where)
    if "outline" in part:
        pixels(part["outline"], where)
        pixels(part["offset"], where)
    elif "text" not in part:
        box(part, sizes, where)


def check_parts(parts: dict[str, Any], sizes: dict[str, Any], tokens: Tokens, subject: str) -> None:
    for key, value in parts.items():
        where = f"{subject}.{key}"
        check_part(record(value, where), sizes, tokens, where)
    if "padding" not in parts.get("root", {}):
        raise InvalidSpecError(Problem.SHAPE, f"{subject}.root")


def variant_key(variant: str, subject: str) -> tuple[str, ...]:
    if not VARIANT.fullmatch(variant):
        raise InvalidSpecError(Problem.VARIANT, subject)
    pairs = variant.split(", ")
    if len({pair.partition("=")[0] for pair in pairs}) != len(pairs):
        raise InvalidSpecError(Problem.DUPLICATE, subject)
    return tuple(sorted(pairs))


def check_variants(name: str, variants: object, sizes: dict[str, Any], tokens: Tokens) -> None:
    seen: set[tuple[str, ...]] = set()
    for variant, parts in record(variants, name).items():
        subject = f"{name} {variant}"
        key = variant_key(variant, subject)
        if key in seen:
            raise InvalidSpecError(Problem.DUPLICATE, subject)
        seen.add(key)
        check_parts(record(parts, subject), sizes, tokens, subject)


def inventory(other: object, components: dict[str, Any]) -> None:
    if not isinstance(other, list) or not all(isinstance(item, str) and item.strip() for item in other):
        raise InvalidSpecError(Problem.SHAPE, "other")
    if len(set(other)) != len(other) or set(other) & components.keys():
        raise InvalidSpecError(Problem.DUPLICATE, "other")


def size_table(value: object, tokens: Tokens) -> dict[str, Any]:
    sizes = record(value, "sizes")
    scale = {size.name: size.pixels for size in tokens.sizes}
    for variable, amount in sizes.items():
        pixels(amount, variable)
        if scale.get(variable) != amount:
            raise InvalidSpecError(Problem.SIZE, f"{variable}: Figma {amount}, tokens {scale.get(variable)}")
    return sizes


def parse(text: str, tokens: Tokens) -> dict[str, Any]:
    document = record(json.loads(text, object_pairs_hook=unique), "spec")
    if document.keys() != {"sizes", "components", "other"}:
        raise InvalidSpecError(Problem.SHAPE, "spec")
    sizes = size_table(document["sizes"], tokens)
    components = record(document["components"], "components")
    inventory(document["other"], components)
    for name, variants in components.items():
        check_variants(name, variants, sizes, tokens)
    return document


def process(root: Path, dump: Path | None) -> None:
    tokens = from_text((root / EXPORT).read_text(encoding="utf-8"))
    path = root / SPEC
    document = parse((dump or path).read_text(encoding="utf-8"), tokens)
    if dump:
        text = json.dumps(document, ensure_ascii=False, indent=2)
        # Match Biome's single-line formatting of the four padding values.
        text = re.sub(r'(?<="padding": )\[[^]]+]', lambda m: json.dumps(json.loads(m[0])), text)
        path.write_text(text + "\n", encoding="utf-8")


def check_budget(root: Path, base: str) -> None:
    lines = (root / COMPONENT_BUDGET).read_text(encoding="utf-8").splitlines()
    if len(set(lines)) != len(lines):
        raise InvalidSpecError(Problem.DUPLICATE, COMPONENT_BUDGET)
    # The introducing PR has no previous list. After that even an empty list stays tracked.
    if not output(["git", "ls-tree", base, "--", COMPONENT_BUDGET], cwd=root):
        return
    previous = output(["git", "show", f"{base}:{COMPONENT_BUDGET}"], cwd=root)
    additions = set(lines).difference(previous.splitlines())
    if additions:
        raise InvalidSpecError(Problem.GROWTH, min(additions))


def main(argv: Sequence[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["import", "check"])
    parser.add_argument("dump", type=Path, nargs="?")
    parser.add_argument("--base", help="also reject additions to this revision's component budget")
    args = parser.parse_args(argv)
    if (args.command == "import") != (args.dump is not None):
        parser.error("only import takes a dump path")
    if args.dump and args.base:
        parser.error("--base is only for check")
    try:
        process(ROOT, args.dump)
        if args.base:
            check_budget(ROOT, args.base)
    except (InvalidSpecError, TokenFormatError, ValueError, OSError, OverflowError, ToolError) as error:
        print(f"Figma components: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

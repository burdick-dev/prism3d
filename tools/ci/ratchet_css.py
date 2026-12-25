"""Isolate declaration values in stylesheets and Lit css templates for the source ratchet."""

import re
from collections.abc import Iterator
from dataclasses import dataclass

COMMENT = r"/\*.*?\*/"
STRING = r""""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'"""
TS_TOKEN = re.compile(rf"{COMMENT}|//[^\n]*|{STRING}|(?P<template>(?P<css>\bcss\s*)?`)|[{{}}]", re.DOTALL)
TEMPLATE_PART = re.compile(r"((?:\\.|[^\\`$]|\$(?!\{))*)(`|\$\{)", re.DOTALL)


def lit_styles(text: str) -> Iterator[str]:
    """Keep static CSS, not JS expressions, strings, comments or unrelated template text."""
    # A closing brace resumes the suspended template for ${...}, but not an ordinary JS block.
    braces: list[tuple[bool, list[str]] | None] = []
    pos = 0
    while token := TS_TOKEN.search(text, pos):
        pos = token.end()
        if token.group() == "{":
            braces.append(None)
            continue
        if token["template"]:
            is_css = bool(token["css"])
            parts: list[str] = []
        elif token.group() == "}" and braces:
            suspended = braces.pop()
            if suspended is None:
                continue
            is_css, parts = suspended
        else:
            continue
        part = TEMPLATE_PART.match(text, pos)
        if not part:
            return
        parts.append(part[1])
        pos = part.end()
        if part[2] == "${":
            braces.append((is_css, parts))
        elif is_css:
            yield " ".join(parts)


@dataclass(frozen=True)
class Declaration:
    property: str
    value: str
    exception: str | None


CSS_TOKEN = re.compile(
    rf"(?P<comment>{COMMENT})|(?P<opaque>{STRING}|(?i:\burl)\((?:{STRING}|\\.|[^)'\"\\])*\))|[;{{}}]",
    re.DOTALL,
)
ALLOW = re.compile(r"/\*\s*allow-(raw-color|raw-type):\s*\S.*\*/", re.DOTALL)


def declarations(css: str) -> Iterator[Declaration]:
    """A selector or at-rule ends at `{`; declarations end at `;`, `}` or the end of a fragment."""
    start = 0
    parts: list[str] = []
    exception = None
    for token in CSS_TOKEN.finditer(css + ";"):
        parts.append(css[start : token.start()])
        start = token.end()
        if token["comment"]:
            if (reason := ALLOW.fullmatch(token.group())) and not "".join(parts).strip():
                exception = reason[1]
            parts.append(" ")
        elif token["opaque"]:
            # A quoted font family is still a literal, but strings and URLs cannot supply color tokens.
            parts.append('""')
        else:
            name, colon, value = "".join(parts).partition(":")
            if token.group() != "{" and colon:
                yield Declaration(name.strip(), value.strip(), exception)
            parts.clear()
            exception = None

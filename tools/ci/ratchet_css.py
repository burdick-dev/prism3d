"""Isolate declaration values in stylesheets and Lit css templates for the source ratchet."""

import re
from collections.abc import Iterator
from dataclasses import dataclass, field

COMMENT = r"/\*.*?\*/"
STRING = r""""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'"""
# A slash can start a regex where an expression is expected, but not after an operand (division).
# Inside the regex, neither escaped slashes nor slashes in a character class end the literal.
REGEX = (
    r"(?:^|(?<=[=(:,;!?&|\[{~%*^<>+-])|\b(?:return|throw|case|yield|await)\b)\s*"
    r"/(?![*/])(?:\\.|\[(?:\\.|[^\\\]\r\n])*\]|[^/\\[\r\n])+/[a-z]*"
)
TS_TOKEN = re.compile(rf"{COMMENT}|//[^\n]*|{REGEX}|{STRING}|(?P<template>(?P<css>\bcss\s*)?`)|[{{}}]", re.DOTALL)
TEMPLATE_PART = re.compile(r"((?:\\.|[^\\`$]|\$(?!\{))*)(`|\$\{)", re.DOTALL)


@dataclass
class Template:
    is_css: bool
    parts: list[str] = field(default_factory=list)


def _template(token: re.Match[str], braces: list[Template | None]) -> Template | None:
    # A closing brace resumes the suspended template for ${...}, but not an ordinary JS block.
    if token["template"]:
        return Template(bool(token["css"]))
    if token.group() == "{":
        braces.append(None)
    if token.group() == "}" and braces:
        return braces.pop()
    return None


def lit_styles(text: str) -> Iterator[str]:
    """Keep static CSS, not JS expressions, strings, comments or unrelated template text."""
    braces: list[Template | None] = []
    pos = 0
    while token := TS_TOKEN.search(text, pos):
        pos = token.end()
        template = _template(token, braces)
        if template is None:
            continue
        part = TEMPLATE_PART.match(text, pos)
        if not part:
            return
        template.parts.append(part[1])
        pos = part.end()
        if part[2] == "${":
            braces.append(template)
        elif template.is_css:
            yield " ".join(template.parts)


@dataclass(frozen=True)
class Declaration:
    property: str
    value: str
    exception: str | None


CSS_TOKEN = re.compile(
    rf"(?P<comment>{COMMENT})|(?P<opaque>{STRING}|(?i:\burl)\((?:{STRING}|\\.|[^)'\"\\])*\))|[;{{}}]",
    re.DOTALL,
)
ALLOW = re.compile(r"/\*\s*allow-(raw-(?:color|type|spacing|radius)):\s*\S.*\*/", re.DOTALL)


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

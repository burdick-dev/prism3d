"""Check that the Markdown docs point at things that exist.

In every tracked Markdown file:

- a relative link leads to a tracked file or folder, and its fragment to a heading of that document
- `just NAME`, `bun run SCRIPT` and `python3 -m tools.MODULE` in code name a recipe, script or module

Every public justfile recipe is also named in the list of local shortcuts.

It reads the checkout only. It does not follow web links, check a path in backticks or run a command.
A command with a placeholder such as `<app>` is skipped. `bun run` must name a script: run a binary with `bunx`.
"""

import json
import posixpath
import re
import sys
from collections.abc import Iterable, Iterator, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from urllib.parse import unquote

from tools.process import ROOT, output

UTF8 = "utf-8"
# The one list that names every public recipe: (document, heading).
RECIPE_LIST = ("docs/development/ci.md", "Local shortcuts")
# `just` alone runs this one; it is not something to look up.
UNLISTED_RECIPES = frozenset({"default"})

FENCE = re.compile(r"\s*(```|~~~)")
HEADING = re.compile(r"(#{1,6})\s+(.*)")
CODE_SPAN = re.compile(r"`[^`]*`")
LINK = re.compile(r"\]\(<?([^)\s>]+)>?(?:\s+\"[^\"]*\")?\)")
REFERENCE = re.compile(r"^\[[^\]]+\]:\s*(\S+)")
SCHEME = re.compile(r"[a-zA-Z][\w+.-]*:|//")
EXPLICIT_ANCHOR = re.compile(r"<a\s+(?:id|name)=\"([^\"]+)\"")
LINK_TEXT = re.compile(r"\[([^\]]*)\]\([^)]*\)")
RECIPE = re.compile(r"@?([a-zA-Z_][\w-]*)(?:\s[^:]*)?:(?!=)")
JUST = re.compile(r"(?<![\w./@-])just\s+([a-z_][\w-]*)")
BUN = re.compile(r"bun run\s+(?:--(cwd|filter)\s+(\S+)\s+)?([^\s`]+)")
MODULE = re.compile(r"python3\s+(?:-\w+\s+)*-m\s+(tools(?:\.\w+)+)")
PLACEHOLDER = re.compile(r"[<>$*{}]")


@dataclass(frozen=True)
class Problem:
    """One thing a document points at that is not there."""

    path: str
    line: int
    message: str


@dataclass(frozen=True)
class Line:
    """A source line split into what is read as prose and what is read as code."""

    number: int
    prose: str
    code: str
    heading: tuple[int, str] | None = None


@dataclass(frozen=True)
class Repository:
    """What the documents may point at."""

    files: frozenset[str]
    folders: frozenset[str]
    anchors: Mapping[str, frozenset[str]]
    recipes: frozenset[str]
    public_recipes: frozenset[str]
    # Keyed by the folder of each package.json; the root is "".
    scripts: Mapping[str, frozenset[str]]
    packages: Mapping[str, str]


def split(text: str) -> list[Line]:
    """Separate fenced blocks and code spans from prose, line by line."""
    lines = []
    fenced = False
    for number, source in enumerate(text.splitlines(), start=1):
        if FENCE.match(source):
            fenced = not fenced
            continue
        lines.append(Line(number, "", source) if fenced else prose_line(number, source))
    return lines


def prose_line(number: int, source: str) -> Line:
    heading = HEADING.fullmatch(source)
    return Line(
        number,
        CODE_SPAN.sub("", source),
        " ".join(CODE_SPAN.findall(source)),
        (len(heading[1]), heading[2]) if heading else None,
    )


def slug(heading: str) -> str:
    """The fragment GitHub gives a heading."""
    text = LINK_TEXT.sub(r"\1", heading).strip().lower()
    return re.sub(r"[^\w\- ]", "", text).replace(" ", "-")


def anchors(lines: Iterable[Line]) -> frozenset[str]:
    """Every fragment a document answers to. A repeated heading gets -1, -2 and so on."""
    found: set[str] = set()
    seen: dict[str, int] = {}
    for line in lines:
        found.update(EXPLICIT_ANCHOR.findall(line.prose))
        if line.heading is None:
            continue
        name = slug(line.heading[1])
        count = seen.get(name, 0)
        seen[name] = count + 1
        found.add(name if count == 0 else f"{name}-{count}")
    return frozenset(found)


def recipes(justfile: str) -> tuple[frozenset[str], frozenset[str]]:
    """Every recipe, and the ones `just --list` shows."""
    names: set[str] = set()
    private: set[str] = set()
    attributes = ""
    for line in justfile.splitlines():
        match = RECIPE.match(line)
        if match is None or line.startswith(("set ", "export ", "alias ", "import ", "mod ")):
            attributes = line if line.startswith("[") else ""
            continue
        names.add(match[1])
        if "private" in attributes or match[1].startswith("_"):
            private.add(match[1])
        attributes = ""
    return frozenset(names), frozenset(names - private)


def folders(files: Iterable[str]) -> frozenset[str]:
    return frozenset(parent.as_posix() for file in files for parent in Path(file).parents) - {"."}


def read_repository(root: Path, files: Sequence[str], documents: Mapping[str, Sequence[Line]]) -> Repository:
    names, public = recipes((root / "justfile").read_text(encoding=UTF8))
    scripts: dict[str, frozenset[str]] = {}
    packages: dict[str, str] = {}
    for file in files:
        if posixpath.basename(file) == "package.json":
            package = json.loads((root / file).read_text(encoding=UTF8))
            folder = posixpath.dirname(file)
            scripts[folder] = frozenset(package.get("scripts", {}))
            packages[package.get("name", "")] = folder
    return Repository(
        frozenset(files),
        folders(files),
        {path: anchors(lines) for path, lines in documents.items()},
        names,
        public,
        scripts,
        packages,
    )


def link_problem(document: str, target: str, repository: Repository) -> str | None:
    """Say what is wrong with one relative link, if anything."""
    path, _, fragment = unquote(target).partition("#")
    found = posixpath.normpath(posixpath.join(posixpath.dirname(document), path)) if path else document
    if found.startswith(".."):
        return f"link leaves the repository: {target}"
    if found != "." and found not in repository.files and found not in repository.folders:
        return f"link to a missing file: {target}"
    if fragment and found in repository.anchors and fragment not in repository.anchors[found]:
        return f"link to a missing heading: {target}"
    return None


def link_problems(document: str, lines: Iterable[Line], repository: Repository) -> Iterator[Problem]:
    for line in lines:
        for target in (*LINK.findall(line.prose), *REFERENCE.findall(line.prose)):
            message = None if SCHEME.match(target) else link_problem(document, target, repository)
            if message:
                yield Problem(document, line.number, message)


def script_folder(flag: str, value: str, repository: Repository) -> str | None:
    """The package.json folder a `bun run` reads, or None when the docs name one that is not there."""
    if not flag:
        return ""
    folder = value.strip("'\"").rstrip("/") if flag == "cwd" else repository.packages.get(value.strip("'\""))
    return folder if folder in repository.scripts else None


def bun_problem(match: re.Match[str], repository: Repository) -> str | None:
    flag, value, script = match[1] or "", match[2] or "", match[3]
    if PLACEHOLDER.search(value + script):
        return None
    folder = script_folder(flag, value, repository)
    if folder is None:
        return f"`bun run` names an unknown package: {value}"
    if script not in repository.scripts[folder]:
        return f"`bun run {script}` is not a script in {posixpath.join(folder, 'package.json')}"
    return None


def module_exists(module: str, repository: Repository) -> bool:
    path = module.replace(".", "/")
    return f"{path}.py" in repository.files or f"{path}/__main__.py" in repository.files


def command_problems(code: str, repository: Repository) -> Iterator[str]:
    """Check each command named in one line of code."""
    for recipe in JUST.findall(code):
        if recipe not in repository.recipes:
            yield f"`just {recipe}` is not a recipe in the justfile"
    for match in BUN.finditer(code):
        message = bun_problem(match, repository)
        if message:
            yield message
    for module in MODULE.findall(code):
        if not module_exists(module, repository):
            yield f"`python3 -m {module}` is not a module in this repository"


def section(lines: Sequence[Line], title: str) -> list[Line]:
    """The lines under a heading, up to the next heading of the same or a higher level."""
    found: list[Line] = []
    level = 0
    for line in lines:
        if level and line.heading and line.heading[0] <= level:
            break
        if level:
            found.append(line)
        elif line.heading and line.heading[1] == title:
            level = line.heading[0]
    return found


def unlisted_recipes(documents: Mapping[str, Sequence[Line]], repository: Repository) -> Iterator[Problem]:
    """Require the list of local shortcuts to name every recipe a person can run."""
    document, title = RECIPE_LIST
    lines = section(documents.get(document, ()), title)
    listed = {recipe for line in lines for recipe in JUST.findall(line.code)}
    if not lines:
        yield Problem(document, 1, f"the {title!r} section that lists the justfile recipes is missing")
        return
    for recipe in sorted(repository.public_recipes - UNLISTED_RECIPES - listed):
        yield Problem(document, lines[0].number, f"`just {recipe}` is not listed under {title!r}")


def check(root: Path, files: Sequence[str]) -> list[Problem]:
    """Check every Markdown file among the repository's tracked files."""
    documents = {file: split((root / file).read_text(encoding=UTF8)) for file in sorted(files) if file.endswith(".md")}
    repository = read_repository(root, files, documents)
    problems = list(unlisted_recipes(documents, repository))
    for document, lines in documents.items():
        problems.extend(link_problems(document, lines, repository))
        problems.extend(
            Problem(document, line.number, message)
            for line in lines
            for message in command_problems(line.code, repository)
        )
    return problems


def main(argv: Sequence[str]) -> int:
    """Check the repository this tool is in, or the checkout given as the only argument."""
    root = Path(argv[0]) if argv else ROOT
    files = list(filter(None, output(["git", "ls-files", "-z"], cwd=root).split("\0")))
    problems = check(root, files)
    for problem in problems:
        print(f"{problem.path}:{problem.line}: {problem.message}", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

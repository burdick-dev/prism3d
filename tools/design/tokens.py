"""Keep the token stylesheet and docs/design/tokens.md generated from the committed Figma export.

  import DUMP   Replace the committed export with what the Figma script returned, then generate.
  generate      Write the generated files from the committed export.
  check         Fail when the export or a generated file is not what this tool would write.

Writes only files in the checkout. It never contacts Figma: docs/design/figma-export.md says how to get a dump.
"""

import argparse
import json
import sys
from collections.abc import Sequence
from pathlib import Path

from tools.design.figma_tokens import Problem, TokenFormatError, Tokens, from_export, from_text, to_text
from tools.design.token_outputs import EXPORT, UTF8, OutputError, outputs
from tools.process import ROOT


def expected(root: Path, tokens: Tokens) -> dict[Path, str]:
    """The export and every generated file as this tool writes them."""
    text = to_text(tokens)
    # The file keeps a group's tokens together, so render from the order it will be read back in.
    return {EXPORT: text, **outputs(root, from_text(text))}


def stale(root: Path) -> list[Path]:
    """The files that differ from what the committed export gives."""
    files = expected(root, from_text((root / EXPORT).read_text(encoding=UTF8)))
    return [path for path, text in files.items() if (root / path).read_text(encoding=UTF8) != text]


def write(root: Path, tokens: Tokens) -> None:
    for path, text in expected(root, tokens).items():
        (root / path).write_text(text, encoding=UTF8)


def describe(problem: Problem) -> str:
    return f"{problem.subject}: {problem.kind.value}. Fix it in Figma and export again."


def import_dump(root: Path, dump: Path) -> list[Problem]:
    """Take a Figma dump as the new export. Nothing is written when the dump has a problem."""
    tokens, problems = from_export(json.loads(dump.read_text(encoding=UTF8)))
    if not problems:
        write(root, tokens)
    return problems


def main(argv: Sequence[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=["import", "generate", "check"])
    parser.add_argument("dump", type=Path, nargs="?", help="the JSON the Figma script returned, for import")
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args(argv)
    if (args.command == "import") != (args.dump is not None):
        parser.error("import takes the dump's path, and the other commands take none")
    try:
        if args.command == "import":
            lines = [describe(problem) for problem in import_dump(args.root, args.dump)]
        elif args.command == "generate":
            write(args.root, from_text((args.root / EXPORT).read_text(encoding=UTF8)))
            lines = []
        else:
            lines = [
                f"{path} is not what the Figma export gives. Run python3 -m tools.design.tokens generate."
                for path in stale(args.root)
            ]
    except (TokenFormatError, OutputError, OSError, ValueError) as error:
        lines = [f"Design tokens: {error}"]
    for line in lines:
        print(line, file=sys.stderr)
    return 1 if lines else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

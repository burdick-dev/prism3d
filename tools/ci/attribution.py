"""Check the PR description and its own commits, excluding GitHub's test merge."""

import json
import os
import re
import subprocess
import sys
from collections.abc import Iterator, Sequence
from pathlib import Path

CREDIT = re.compile(
    r"^\s*(?:[-*]\s+)?(?:🤖\s*)?(?:#{1,6}\s+)?"
    r"(?:co-authored-by:|assisted-by:|generated-by:|"
    r"(?:generated|written|created|assisted|powered|summary) (?:with|by) |"
    r"apply suggestion from )\s*(.*)$",
    re.IGNORECASE,
)
AGENT = re.compile(
    r"\b(?:Claude(?: Code| Opus| Sonnet| Fable| Haiku)|(?:GitHub )?Copilot|ChatGPT|Codex|"
    r"Cursor|Devin AI|Gemini|CodeRabbit|OpenAI|Delta Cloud Runner|AI agent)\b|"
    r"^(?:Claude|Devin|AI|Delta)$|\[bot\]",
    re.IGNORECASE,
)
AGENT_EMAIL = re.compile(r"noreply@(?:anthropic|cursor|openai)\.com|runner@delta\.dev", re.IGNORECASE)
# An em dash, an en dash or two hyphens, then a name.
SIGNATURE = re.compile(r"^\s*(?:\u2014|\u2013|--)\s+(.+)$")
FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})(.*)$")


def is_agent_credit(line: str) -> bool:
    """Say whether one line credits or is signed by an agent."""
    credit = CREDIT.match(line)
    match = credit or SIGNATURE.match(line)
    if not match:
        return False
    name, _, address = match[1].partition("<")
    if AGENT_EMAIL.fullmatch(address.strip().removesuffix(">")):
        return True
    name = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", name).strip(" \t.*_`!?,;:")
    # A signature must be just a name, not a sentence mentioning a tool.
    return bool(AGENT.search(name) if credit else AGENT.fullmatch(name))


def has_credit(text: str) -> bool:
    """Say whether a description or commit message credits an agent outside a fenced example."""
    fence = ""
    for line in text.splitlines():
        if marker := FENCE.match(line):
            if not fence:
                fence = marker[1]
            elif marker[1].startswith(fence) and not marker[2].strip():
                fence = ""
        elif not fence and is_agent_credit(line):
            return True
    return False


def violations(body: str | None, base: str, head: str) -> Iterator[str]:
    """Name each place that credits an agent: the description, or a commit unique to the pull request."""
    if has_credit(body or ""):
        yield "PR description"
    log = subprocess.check_output(["git", "log", "--format=%H%x00%B", "-z", f"{base}..{head}", "--"])
    fields = log.decode(errors="replace").removesuffix("\0").split("\0") if log else []
    for sha, message in zip(fields[::2], fields[1::2], strict=True):
        if has_credit(message):
            yield f"commit {sha[:12]}"


def main(argv: Sequence[str]) -> int:
    """Check the pull request described by the event file GitHub Actions provides."""
    del argv
    pr = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())["pull_request"]
    problems = list(violations(pr["body"], pr["base"]["sha"], pr["head"]["sha"]))
    if problems:
        print("Remove agent credits from: " + ", ".join(problems), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

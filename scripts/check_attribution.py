"""Check the event's PR body and actual head commits, not GitHub's test merge."""

import json
import os
import re
import subprocess
import sys
from pathlib import Path


CREDIT = re.compile(
    r"^\s*(?:[-*]\s+)?(?:🤖\s*)?(?:#{1,6}\s+)?"
    r"(?:co-authored-by:|assisted-by:|generated-by:|"
    r"(?:generated|written|created|assisted|powered|summary) (?:with|by) |"
    r"apply suggestion from )\s*(.*)$",
    re.IGNORECASE,
)
AGENT = re.compile(
    r"\b(?:Claude(?: Code| Opus| Sonnet| Fable| Haiku)|Copilot|ChatGPT|Codex|"
    r"Cursor|Devin AI|Gemini|CodeRabbit|OpenAI|Delta Cloud Runner|AI agent)\b|"
    r"^(?:Claude|Devin|AI|Delta)\s*$|"
    r"<(?:noreply@(?:anthropic\.com|cursor\.com|openai\.com)|runner@delta\.dev)>|\[bot\]",
    re.IGNORECASE,
)


def has_credit(text):
    for line in text.splitlines():
        match = CREDIT.match(line)
        if match and AGENT.search(match[1]):
            return True
    return False


def violations(pr):
    if has_credit(pr["body"] or ""):
        yield "PR description"
    commits = subprocess.check_output([
        "git", "log", "--format=%H%x00%B", "-z", f'{pr["base"]["sha"]}..{pr["head"]["sha"]}', "--"
    ])
    fields = commits.decode(errors="replace").split("\0")
    for sha, message in zip(fields[::2], fields[1::2]):
        if has_credit(message):
            yield f"commit {sha[:12]}"


if __name__ == "__main__":
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
    problems = list(violations(event["pull_request"]))
    if problems:
        sys.exit("Remove agent credits from: " + ", ".join(problems))

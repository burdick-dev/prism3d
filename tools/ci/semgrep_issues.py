"""Prepare Semgrep reports and create GitHub issues from trusted main scans only."""

import argparse
import json
import os
import re
import sys
from collections.abc import Mapping
from dataclasses import asdict, dataclass
from pathlib import Path, PurePosixPath
from string import punctuation
from tempfile import TemporaryDirectory
from textwrap import indent

from tools.ci.semgrep_supply_chain import SEVERITY_LABELS, Blocking, Dependency, blocking_advisories, dependency_match
from tools.process import ToolError, output, run

MAIN_EVENTS = frozenset({"push", "schedule", "workflow_dispatch"})
FINGERPRINT = r"[a-f0-9]{64}(?:[a-f0-9]{64})?_[0-9]+"
ISSUE_MARKER = re.compile(rf"^<!-- semgrep-finding: ({FINGERPRINT}) -->$", re.MULTILINE)
SEVERITIES = {"ERROR": "high", "HIGH": "high", "CRITICAL": "critical"}
ISSUE_SEVERITIES = {*SEVERITIES.values(), *SEVERITY_LABELS}
LABELS = {
    "semgrep": ("5319e7", "Security finding filed by Semgrep"),
    "high": ("d73a4a", "High-severity issue"),
    "critical": ("b60205", "Critical-severity issue"),
    **SEVERITY_LABELS,
}
ISSUE_TITLE_LIMIT = 256  # GitHub rejects longer titles.
ISSUE_TYPE = "Bug"
MESSAGE_LIMIT = 1_500
CLASSIFICATION_LIMIT = 160
CLASSIFICATION_ITEMS = 8
EXCERPT_LINES = 12
EXCERPT_COLUMNS = 180
# Escaped report text must not produce mentions, links, or Markdown structure.
MARKDOWN_TEXT = str.maketrans({character: f"&#{ord(character)};" for character in punctuation})


@dataclass(frozen=True)
class Finding:
    fingerprint: str
    severity: str
    rule: str
    path: str
    line: int
    end_line: int | None = None
    message: str = ""
    confidence: str = ""
    cwes: tuple[str, ...] = ()
    vulnerability_classes: tuple[str, ...] = ()
    owasp: tuple[str, ...] = ()
    dependency: Dependency | None = None

    @classmethod
    def parse(cls, value: object) -> "Finding":
        fields = record(value)
        fingerprint = matching_text(fields.get("fingerprint"), FINGERPRINT, "AppSec Platform fingerprint")
        rule = matching_text(fields.get("rule"), r"[A-Za-z0-9_.-]+", "rule ID")
        severity = fields.get("severity")
        if not isinstance(severity, str) or severity not in ISSUE_SEVERITIES:
            raise ToolError("Unexpected severity in Semgrep issue report")
        path, line = source_location(fields.get("path"), fields.get("line"))
        return cls(
            fingerprint,
            severity,
            rule,
            path,
            line,
            end_line=match_end(fields.get("end_line"), line),
            message=plain_text(fields.get("message"), MESSAGE_LIMIT),
            confidence=confidence_level(fields.get("confidence")),
            cwes=cwe_ids(fields.get("cwes")),
            vulnerability_classes=classification_values(fields.get("vulnerability_classes")),
            owasp=classification_values(fields.get("owasp")),
            dependency=Dependency.parse(fields["dependency"]) if fields.get("dependency") is not None else None,
        )

    def labels(self) -> list[str]:
        return ["semgrep", self.severity]

    def classification_details(self) -> list[str]:
        values = {
            "Confidence": self.confidence.title(),
            "Vulnerability class": ", ".join(self.vulnerability_classes),
            "CWE": ", ".join(self.cwes),
            "OWASP": ", ".join(self.owasp),
        }
        return [f"- **{label}:** {value.translate(MARKDOWN_TEXT)}" for label, value in values.items() if value]

    def issue(self, repo: str, sha: str, run_id: str, source: str = "") -> dict[str, object]:
        location = f"lines {self.line}-{self.end_line}" if self.end_line else f"line {self.line}"
        if self.dependency:
            subject = f"{self.dependency.package}: {self.dependency.advisory}"
            location_label = "Lockfile"
            reference = f"[Semgrep advisory](https://semgrep.dev/orgs/-/supply-chain/advisories?q={self.rule})"
        else:
            subject = f"{self.rule} in {self.path}:{self.line}"
            location_label = "Location"
            reference = f"[Semgrep rule](https://semgrep.dev/r/{self.rule})"
        details = [
            f"- **Severity:** {self.severity.title()}",
            f"- **{location_label}:** {self.path.translate(MARKDOWN_TEXT)}, {location}",
            f"- **Scanned commit:** `{sha}`",
            *self.classification_details(),
        ]
        if self.dependency:
            details.extend(
                f"- **{key}:** {value.translate(MARKDOWN_TEXT)}" for key, value in self.dependency.details().items()
            )
        body = ["\n".join(details)]
        if self.message:
            body.append(f"### Why Semgrep flagged it\n\n{self.message.translate(MARKDOWN_TEXT)}")
        excerpt = "" if self.dependency else source_excerpt(source, self.line, self.end_line or self.line)
        if excerpt:
            body.append(f"### Matched code\n\n{excerpt}")
        body.extend(
            [
                f"{reference} · [Workflow run](https://github.com/{repo}/actions/runs/{run_id})",
                f"<!-- semgrep-finding: {self.fingerprint} -->",
            ]
        )
        return {
            "title": f"[Semgrep {self.severity.title()}] {subject}"[:ISSUE_TITLE_LIMIT],
            "body": "\n\n".join(body),
            "type": ISSUE_TYPE,
            "labels": self.labels(),
        }


def matching_text(value: object, pattern: str, field: str) -> str:
    if not isinstance(value, str) or not re.fullmatch(pattern, value):
        raise ToolError(f"Missing or invalid {field} in Semgrep issue report")
    return value


def source_location(value: object, line: object) -> tuple[str, int]:
    if not isinstance(value, str) or not value.isprintable() or type(line) is not int or line < 1:
        raise ToolError("Unexpected source location in Semgrep issue report")
    path = PurePosixPath(value)
    if path.is_absolute() or ".." in path.parts or not path.parts:
        raise ToolError("Expected a repository-relative path in Semgrep issue report")
    return value, line


def match_end(value: object, start: int) -> int | None:
    return value if type(value) is int and value > start else None


def plain_text(value: object, limit: int) -> str:
    if not isinstance(value, str):
        return ""
    text = " ".join("".join(character if character.isprintable() else " " for character in value).split())
    return f"{text[:limit]}…" if len(text) > limit else text


def confidence_level(value: object) -> str:
    return value if isinstance(value, str) and value in {"LOW", "MEDIUM", "HIGH"} else ""


def cwe_ids(value: object) -> tuple[str, ...]:
    entries = value if isinstance(value, list) else [value]
    ids = (match.group(0) for item in entries if isinstance(item, str) if (match := re.match(r"CWE-\d+\b", item)))
    return tuple(dict.fromkeys(ids))


def classification_values(value: object) -> tuple[str, ...]:
    entries = value if isinstance(value, list) else [value]
    texts = (text for item in entries if (text := plain_text(item, CLASSIFICATION_LIMIT)))
    return tuple(dict.fromkeys(texts))[:CLASSIFICATION_ITEMS]


def source_excerpt(source: str, first: int, last: int) -> str:
    last_shown = min(last, first + EXCERPT_LINES - 1)
    lines = source.splitlines()[first - 1 : last_shown]
    if not lines:
        return ""
    excerpt = [f"{line[:EXCERPT_COLUMNS]}…" if len(line) > EXCERPT_COLUMNS else line for line in lines]
    if last_shown < last:
        excerpt.append("…")
    return indent("\n".join(excerpt), "    ")


def source_at_commit(sha: str, path: str) -> str:
    try:
        # Read only a tracked blob from the scanned commit, never a workspace file or a scanner snippet.
        return output(["git", "cat-file", "blob", f"{sha}:{path}"])
    except (ToolError, UnicodeError):
        return ""


def record(value: object) -> dict[str, object]:
    if not isinstance(value, dict):
        raise ToolError("Expected an object in a Semgrep or GitHub report")
    return value


def items(value: object) -> list[object]:
    if not isinstance(value, list):
        raise ToolError("Expected a list in a Semgrep or GitHub report")
    return value


def code_security_match(extra: Mapping[str, object]) -> bool:
    return (
        extra.get("is_ignored") is not True
        and extra.get("sca_info") is None
        and extra.get("secret_hash") is None
        and extra.get("validation_state") in (None, "NO_VALIDATOR")
        and record(extra.get("metadata", {})).get("category") == "security"
    )


def _issue_finding(match: dict[str, object], blocked: Blocking) -> Finding | None:
    extra = record(match.get("extra"))
    metadata = record(extra.get("metadata", {}))
    dependency = dependency_match(match, extra, blocked)
    severity = SEVERITIES.get(str(extra.get("severity")))
    location: dict[str, object]
    if dependency is not None:
        location = {
            "path": dependency.lockfile,
            "line": dependency.line,
            "severity": dependency.severity,
            "fingerprint": dependency.details.fingerprint,
            "dependency": asdict(dependency.details),
        }
    elif severity and code_security_match(extra):
        location = {
            "path": match.get("path"),
            "line": record(match.get("start")).get("line"),
            "end_line": record(match.get("end", {})).get("line"),
            "severity": severity,
            "fingerprint": extra.get("fingerprint"),
        }
    else:
        return None
    return Finding.parse(
        {
            **location,
            "rule": match.get("check_id"),
            "message": extra.get("message"),
            "confidence": metadata.get("confidence"),
            "cwes": metadata.get("cwe"),
            "vulnerability_classes": metadata.get("vulnerability_class"),
            "owasp": metadata.get("owasp"),
        }
    )


def issue_findings(report: object, rendered: str = "") -> list[Finding]:
    blocked = blocking_advisories(rendered)
    findings: dict[str, Finding] = {}
    for value in items(record(report).get("results")):
        if finding := _issue_finding(record(value), blocked):
            findings.setdefault(finding.fingerprint, finding)
    return list(findings.values())


def require_main(env: Mapping[str, str]) -> None:
    if env.get("GITHUB_REF") != "refs/heads/main" or env.get("GITHUB_EVENT_NAME") not in MAIN_EVENTS:
        raise ToolError("Semgrep issue reporting requires a trusted scan of main")


def scan(report: Path, env: Mapping[str, str]) -> int:
    require_main(env)
    with TemporaryDirectory() as directory:
        raw = Path(directory) / "semgrep.json"
        rendered = Path(directory) / "semgrep.txt"
        result = run(
            ["semgrep", "ci", "--no-suppress-errors", "--json-output", raw, "--text-output", rendered],
            check=False,
        )
        # Exit 1 means the scan completed with blocking findings; preserve that status after collecting them.
        if result.returncode not in (0, 1):
            return result.returncode
        findings = issue_findings(json.loads(raw.read_text(encoding="utf-8")), rendered.read_text(encoding="utf-8"))
    if findings:
        report.write_text(json.dumps([asdict(finding) for finding in findings]), encoding="utf-8")
        with Path(env["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as outputs:
            outputs.write("report=true\n")
    return result.returncode


def github_pages(endpoint: str, *parameters: str) -> list[dict[str, object]]:
    pages = json.loads(output(["gh", "api", endpoint, "--method", "GET", "--paginate", "--slurp", *parameters]))
    return [record(item) for page in items(pages) for item in items(page)]


def request_create(endpoint: str, fields: dict[str, object]) -> str:
    return run(
        ["gh", "api", endpoint, "--method", "POST", "--input", "-"], stdin=json.dumps(fields), capture=True
    ).stdout


def existing_fingerprints(endpoint: str) -> set[str]:
    fingerprints: set[str] = set()
    for issue in github_pages(endpoint, "-f", "state=all", "-f", "labels=semgrep", "-f", "per_page=100"):
        body = issue.get("body")
        if "pull_request" not in issue and isinstance(body, str):
            fingerprints.update(ISSUE_MARKER.findall(body))
    return fingerprints


def ensure_labels(endpoint: str, findings: list[Finding]) -> None:
    names = {label.get("name") for label in github_pages(endpoint, "-f", "per_page=100")}
    required = {label for finding in findings for label in finding.labels()}
    for name in sorted(required - names):
        color, description = LABELS[name]
        request_create(endpoint, {"name": name, "color": color, "description": description})


def create_issue(endpoint: str, finding: Finding, repo: str, sha: str, run_id: str) -> None:
    source = "" if finding.dependency else source_at_commit(sha, finding.path)
    fields = finding.issue(repo, sha, run_id, source)
    created = record(json.loads(request_create(endpoint, fields)))
    issue_type = created.get("type")
    if not isinstance(issue_type, dict) or issue_type.get("name") != ISSUE_TYPE:
        raise ToolError(f"GitHub created issue #{created.get('number')} without type {ISSUE_TYPE}")


def publish(report: Path, env: Mapping[str, str]) -> None:
    require_main(env)
    repo, run_id = env["GITHUB_REPOSITORY"], env["GITHUB_RUN_ID"]
    sha = matching_text(env.get("GITHUB_SHA"), r"[a-f0-9]{40}", "GitHub commit SHA")
    if not env.get("GH_TOKEN"):
        raise ToolError("Missing GitHub token for Semgrep issue reporting")
    issues = f"repos/{repo}/issues"
    findings = [Finding.parse(value) for value in items(json.loads(report.read_text(encoding="utf-8")))]
    if not findings:
        return
    seen = existing_fingerprints(issues)
    pending = {finding.fingerprint: finding for finding in findings if finding.fingerprint not in seen}
    if pending:
        ensure_labels(f"repos/{repo}/labels", list(pending.values()))
    for finding in pending.values():
        create_issue(issues, finding, repo, sha, run_id)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("scan", "publish"))
    parser.add_argument("report", type=Path)
    args = parser.parse_args(argv)
    try:
        if args.command == "scan":
            return scan(args.report, os.environ)
        publish(args.report, os.environ)
    except (OSError, KeyError, ValueError, ToolError) as error:
        print(f"Semgrep issue reporting failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

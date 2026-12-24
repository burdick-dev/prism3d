"""Prepare Semgrep reports and create GitHub issues from trusted main scans only."""

import argparse
import json
import os
import re
import sys
from collections.abc import Mapping
from dataclasses import asdict, dataclass
from pathlib import Path, PurePosixPath
from tempfile import TemporaryDirectory
from urllib.parse import quote

from tools.process import ToolError, output, run

MAIN_EVENTS = frozenset({"push", "schedule", "workflow_dispatch"})
FINGERPRINT = r"[a-f0-9]{64}(?:[a-f0-9]{64})?_[0-9]+"
ISSUE_MARKER = re.compile(rf"^<!-- semgrep-finding: ({FINGERPRINT}) -->$", re.MULTILINE)
SEVERITIES = {"ERROR": "high", "HIGH": "high", "CRITICAL": "critical"}
LABELS = {
    "semgrep": ("5319e7", "Security finding filed by Semgrep"),
    "semgrep-high": ("d73a4a", "High-severity Semgrep Code finding"),
    "semgrep-critical": ("b60205", "Critical-severity Semgrep Code finding"),
}
ISSUE_TITLE_LIMIT = 256  # GitHub rejects longer titles.


@dataclass(frozen=True)
class Finding:
    fingerprint: str
    severity: str
    rule: str
    path: str
    line: int

    @classmethod
    def parse(cls, value: object) -> "Finding":
        fields = record(value)
        fingerprint = matching_text(fields.get("fingerprint"), FINGERPRINT, "AppSec Platform fingerprint")
        rule = matching_text(fields.get("rule"), r"[A-Za-z0-9_.-]+", "rule ID")
        severity = fields.get("severity")
        if not isinstance(severity, str) or severity not in SEVERITIES.values():
            raise ToolError("Unexpected severity in Semgrep issue report")
        path, line = source_location(fields.get("path"), fields.get("line"))
        return cls(fingerprint, severity, rule, path, line)

    def issue(self, repo: str, sha: str, run_id: str) -> dict[str, object]:
        base = f"https://github.com/{repo}"
        location = f"{base}/blob/{sha}/{quote(self.path)}#L{self.line}"
        title = f"[Semgrep {self.severity.title()}] {self.rule} in {self.path}:{self.line}"
        body = (
            f"Semgrep reported a **{self.severity}** severity Code finding on `main`.\n\n"
            f"- [Rule: {self.rule}](https://semgrep.dev/r/{self.rule})\n"
            f"- [File at the scanned commit, line {self.line}]({location})\n"
            f"- [Semgrep workflow run]({base}/actions/runs/{run_id})\n\n"
            f"<!-- semgrep-finding: {self.fingerprint} -->"
        )
        return {"title": title[:ISSUE_TITLE_LIMIT], "body": body, "labels": ["semgrep", f"semgrep-{self.severity}"]}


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


def issue_findings(report: object) -> list[Finding]:
    findings: dict[str, Finding] = {}
    for value in items(record(report).get("results")):
        match = record(value)
        extra = record(match.get("extra"))
        raw_severity = extra.get("severity")
        severity = SEVERITIES.get(raw_severity) if isinstance(raw_severity, str) else None
        if severity is None or not code_security_match(extra):
            continue
        finding = Finding.parse(
            {
                "fingerprint": extra.get("fingerprint"),
                "severity": severity,
                "rule": match.get("check_id"),
                "path": match.get("path"),
                "line": record(match.get("start")).get("line"),
            }
        )
        findings.setdefault(finding.fingerprint, finding)
    return list(findings.values())


def require_main(env: Mapping[str, str]) -> None:
    if env.get("GITHUB_REF") != "refs/heads/main" or env.get("GITHUB_EVENT_NAME") not in MAIN_EVENTS:
        raise ToolError("Semgrep issue reporting requires a trusted scan of main")


def scan(report: Path, env: Mapping[str, str]) -> int:
    require_main(env)
    with TemporaryDirectory() as directory:
        raw = Path(directory) / "semgrep.json"
        result = run(["semgrep", "ci", "--no-suppress-errors", "--json-output", raw], check=False)
        # Exit 1 means the scan completed with blocking findings; preserve that status after collecting them.
        if result.returncode not in (0, 1):
            return result.returncode
        findings = issue_findings(json.loads(raw.read_text(encoding="utf-8")))
    if findings:
        report.write_text(json.dumps([asdict(finding) for finding in findings]), encoding="utf-8")
        with Path(env["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as outputs:
            outputs.write("report=true\n")
    return result.returncode


def github_pages(endpoint: str, *parameters: str) -> list[dict[str, object]]:
    pages = json.loads(output(["gh", "api", endpoint, "--method", "GET", "--paginate", "--slurp", *parameters]))
    return [record(item) for page in items(pages) for item in items(page)]


def request_create(endpoint: str, fields: dict[str, object]) -> None:
    run(["gh", "api", endpoint, "--method", "POST", "--input", "-", "--silent"], stdin=json.dumps(fields))


def existing_fingerprints(endpoint: str) -> set[str]:
    fingerprints: set[str] = set()
    for issue in github_pages(endpoint, "-f", "state=all", "-f", "labels=semgrep", "-f", "per_page=100"):
        body = issue.get("body")
        if "pull_request" not in issue and isinstance(body, str):
            fingerprints.update(ISSUE_MARKER.findall(body))
    return fingerprints


def ensure_labels(endpoint: str, findings: list[Finding]) -> None:
    names = {label.get("name") for label in github_pages(endpoint, "-f", "per_page=100")}
    required = {"semgrep", *(f"semgrep-{finding.severity}" for finding in findings)}
    for name in sorted(required - names):
        color, description = LABELS[name]
        request_create(endpoint, {"name": name, "color": color, "description": description})


def publish(report: Path, env: Mapping[str, str]) -> None:
    require_main(env)
    repo, sha, run_id = (env[name] for name in ("GITHUB_REPOSITORY", "GITHUB_SHA", "GITHUB_RUN_ID"))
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
        request_create(issues, finding.issue(repo, sha, run_id))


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

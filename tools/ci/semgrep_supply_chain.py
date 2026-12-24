"""Join Semgrep's final blocking markers to its structured dependency results."""

import hashlib
import json
import re
from collections.abc import Mapping
from dataclasses import dataclass
from typing import Self

# App policy decisions appear in Semgrep's text formatter after upload, not in
# JSON's rule-level dev.semgrep.actions. Match the location and full rule title.
_ANSI = re.compile(r"\x1b\[[0-9;]*m")
_LOCATION = re.compile(r"(?m)^ {4}([^\s\u276f❱].*?) *$")
_BLOCK = re.compile(r"(?m)^ {1,6}\u276f*❱ +([^\n]+(?:\n {5}\S[^\n]*)*)\n +❰❰ Blocking ❱❱ *$")
_TOKEN = re.compile(r"[A-Za-z0-9_@./:!~+-]{1,256}")
_SEVERITY = {"CRITICAL": "critical", "HIGH": "high", "MODERATE": "medium", "MEDIUM": "medium", "LOW": "low"}
SEVERITY_LABELS = {
    "medium": ("fbca04", "Medium-severity issue"),
    "low": ("0e8a16", "Low-severity issue"),
    "unknown": ("ededed", "Severity not reported"),
}
Blocking = set[tuple[str, str]]


def _compact(title: str) -> str:
    return "".join(title.split())


def blocking_advisories(text: str) -> Blocking:
    sections = _LOCATION.split(_ANSI.sub("", text))
    return {
        (location, _compact(title))
        for location, matches in zip(sections[1::2], sections[2::2], strict=True)
        for title in _BLOCK.findall(matches)
    }


def _fields(value: object) -> dict[str, object]:
    return value if isinstance(value, dict) else {}


def _token(value: object) -> str:
    return value if isinstance(value, str) and _TOKEN.fullmatch(value) else ""


def _fixed_versions(value: object, package: str) -> tuple[str, ...]:
    entries = value if isinstance(value, list) else []
    return tuple(sorted({version for entry in entries if (version := _token(_fields(entry).get(package)))}))


@dataclass(frozen=True)
class Dependency:
    ecosystem: str
    package: str
    advisory: str
    version: str
    fixed_versions: tuple[str, ...]

    @classmethod
    def parse(cls, value: object) -> Self:
        fields = _fields(value)
        ecosystem, package, advisory, version = (
            _token(fields.get(key)) for key in ("ecosystem", "package", "advisory", "version")
        )
        if not all((ecosystem, package, advisory, version)):
            raise ValueError("Invalid package, advisory or version in the Semgrep issue report")
        versions = fields.get("fixed_versions")
        fixed = tuple(filter(None, map(_token, versions))) if isinstance(versions, (tuple, list)) else ()
        return cls(ecosystem, package, advisory, version, fixed)

    @property
    def fingerprint(self) -> str:
        package = re.sub(r"[-_.]+", "-", self.package.lower()) if self.ecosystem == "pypi" else self.package
        key = json.dumps(["semgrep-supply-chain", self.ecosystem, package, self.advisory.upper()])
        return hashlib.sha256(key.encode()).hexdigest() + "_0"

    def details(self) -> dict[str, str]:
        return {
            "Package": f"{self.package} ({self.ecosystem})",
            "Advisory": self.advisory,
            "Installed version": self.version,
            "Fixed versions": ", ".join(self.fixed_versions) or "Not reported by Semgrep",
            "Policy": "Blocking",
        }


@dataclass(frozen=True)
class BlockingDependency:
    details: Dependency
    severity: str
    lockfile: str
    line: int


def _reported_blocking(path: object, lockfile: str, title: str, blocked: Blocking) -> bool:
    return isinstance(path, str) and (
        (path, title) in blocked or (f"{path} with lockfile {lockfile}", title) in blocked
    )


def _lockfile_line(value: object) -> int:
    return value if type(value) is int and value > 0 else 1


def dependency_match(
    match: Mapping[str, object], extra: Mapping[str, object], blocked: Blocking
) -> BlockingDependency | None:
    if extra.get("is_ignored") is True:
        return None
    metadata = _fields(extra.get("metadata"))
    dependency = _fields(_fields(extra.get("sca_info")).get("dependency_match"))
    found = _fields(dependency.get("found_dependency"))
    package = _token(found.get("package"))
    advisory = _token(metadata.get("sca-vuln-database-identifier"))
    lockfile = dependency.get("lockfile")
    if not package or not advisory or not isinstance(lockfile, str):
        return None
    title = _compact(f"{package} - {advisory}")
    if not _reported_blocking(match.get("path"), lockfile, title, blocked):
        return None
    details = Dependency.parse(
        {
            "package": package,
            "advisory": advisory,
            "version": found.get("version"),
            "ecosystem": found.get("ecosystem"),
            "fixed_versions": _fixed_versions(metadata.get("sca-fix-versions"), package),
        }
    )
    severity = _SEVERITY.get(str(metadata.get("sca-severity")), "unknown")
    return BlockingDependency(details, severity, lockfile, _lockfile_line(found.get("line_number")))

"""The coverage owner flags and their non-overlapping source roots, read from Codecov's configuration."""

import json
import re
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path, PurePosixPath

from tools.process import ToolError, output, run


@dataclass(frozen=True)
class Owner:
    """One flag associated with a language and a set of repository-relative source prefixes."""

    flag: str
    roots: tuple[str, ...]

    @property
    def language(self) -> str:
        return "web" if self.flag.endswith("-web") else "rust"

    def owns(self, path: str) -> bool:
        return path.startswith(self.roots)


def relative_source(name: str, workspace: Path | None = None) -> str | None:
    """Use repository-relative POSIX paths; LLVM may report absolute paths in the runner's checkout."""
    path = PurePosixPath(name)
    if path.is_absolute():
        if workspace is None or not path.is_relative_to(workspace):
            return None
        path = path.relative_to(workspace)
    if not path.parts or ".." in path.parts or "\\" in name:
        return None
    return path.as_posix()


def parse_owners(value: object) -> dict[str, Owner]:
    """Read literal path prefixes and reject any configuration that could assign files twice."""
    if not isinstance(value, dict) or not value:
        raise ToolError("Codecov has no coverage owner flags")
    owners: dict[str, Owner] = {}
    roots: dict[str, str] = {}
    for flag, rule in value.items():
        if not isinstance(flag, str) or not re.fullmatch(r"[a-z][a-z0-9-]+-(service|web)", flag):
            raise ToolError(f"Invalid coverage owner flag: {flag!r}")
        if not isinstance(rule, dict) or rule.get("carryforward") is not True:
            raise ToolError(f"Coverage owner {flag} must carry forward")
        paths = rule.get("paths")
        if not isinstance(paths, list) or not paths:
            raise ToolError(f"Missing source roots for {flag}")
        prefixes = []
        for path in paths:
            if not isinstance(path, str) or not re.fullmatch(r"(?:[a-z0-9_-]+/)+", path):
                raise ToolError(f"Coverage owner {flag} needs a literal directory prefix, not {path!r}")
            for other, other_flag in roots.items():
                if other.startswith(path) or path.startswith(other):
                    raise ToolError(f"Overlapping coverage roots: {flag}:{path} and {other_flag}:{other}")
            roots[path] = flag
            prefixes.append(path)
        owners[flag] = Owner(flag, tuple(prefixes))
    return owners


def read_owners(path: Path = Path("codecov.yml")) -> dict[str, Owner]:
    """Use the same source ownership for Codecov and for the LCOV that is uploaded."""
    return parse_owners(json.loads(output(["yq", "-o=json", ".flags", path])))


def owners_at(sha: str) -> dict[str, Owner]:
    """A newly added owner has no suite or coverage on the merge's first parent."""
    config = output(["git", "show", f"{sha}:codecov.yml"])
    flags = run(["yq", "-o=json", ".flags", "-"], stdin=config, capture=True)
    return parse_owners(json.loads(flags.stdout))


def select(value: str, owners: Mapping[str, Owner]) -> list[Owner]:
    """Read the selector's JSON array; only the complete workflow needs the `all` shorthand."""
    if value == "all":
        return list(owners.values())
    try:
        flags = json.loads(value)
    except json.JSONDecodeError as error:
        raise ToolError("Coverage owners must be a JSON array of owner flags") from error
    if not isinstance(flags, list) or not flags or not all(isinstance(flag, str) for flag in flags):
        raise ToolError("Expected a nonempty JSON array of coverage owner flags")
    if len(set(flags)) != len(flags):
        raise ToolError("Duplicate coverage owner flags")
    unknown = sorted(set(flags) - owners.keys())
    if unknown:
        raise ToolError(f"Unknown coverage owners: {', '.join(unknown)}")
    return [owners[flag] for flag in flags]

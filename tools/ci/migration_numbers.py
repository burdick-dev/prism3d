"""Reject duplicate SQLx versions in the PR checkout before building the services."""

import sys
from collections import defaultdict
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class Unnumbered:
    """A migration whose name does not start with its version (NNNN_description.sql)."""

    path: Path


@dataclass(frozen=True)
class Duplicate:
    """Two or more migrations in one history that claim the same version."""

    version: int
    paths: tuple[Path, ...]


class NoHistoriesError(Exception):
    """No migration directory was found, so nothing was checked."""


def check_numbers(migrations: Path) -> list[Unnumbered | Duplicate]:
    """Check one SQLx history."""
    problems: list[Unnumbered | Duplicate] = []
    versions: defaultdict[int, list[Path]] = defaultdict(list)
    for path in sorted(migrations.rglob("*.sql")):
        prefix = path.name.partition("_")[0]
        try:
            versions[int(prefix)].append(path)
        except ValueError:
            problems.append(Unnumbered(path))
    problems.extend(Duplicate(version, tuple(paths)) for version, paths in versions.items() if len(paths) > 1)
    return problems


def check_repository(root: Path) -> list[Unnumbered | Duplicate]:
    """Check every service's history under the repository root. Each service numbers its own."""
    histories = sorted(
        [
            *root.glob("crates/*/migrations"),
            *root.glob("apps/*/service/migrations"),
            *root.glob("host/service/migrations"),
            *root.glob("storage/service/migrations/*/"),
        ]
    )
    if not histories:
        raise NoHistoriesError
    return [problem for migrations in histories for problem in check_numbers(migrations)]


def describe(problem: Unnumbered | Duplicate) -> str:
    """Say what is wrong in one line."""
    if isinstance(problem, Unnumbered):
        return f"Expected a numbered migration (NNNN_description.sql): {problem.path}"
    return f"Duplicate migration number {problem.version}: " + ", ".join(map(str, problem.paths))


def main(argv: Sequence[str]) -> int:
    """Check the repository in the current directory, or the one given as the only argument."""
    root = Path(argv[0]) if argv else Path()
    try:
        problems = check_repository(root)
    except NoHistoriesError:
        print("No migration directories found. Run from the repository root.", file=sys.stderr)
        return 1
    for problem in problems:
        print(describe(problem), file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

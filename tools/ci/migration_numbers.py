"""Reject duplicate SQLx versions in the PR checkout before building the services."""

import sys
from collections import defaultdict
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path

PAIRED_HISTORIES = (
    "apps/filament/service/migrations",
    "apps/printers/service/migrations",
    "apps/production/service/migrations",
    "apps/projects/service/migrations",
    "host/service/migrations",
    "observations/service/migrations",
)


@dataclass(frozen=True)
class Unnumbered:
    """A migration whose name does not start with its version (NNNN_description.sql)."""

    path: Path


@dataclass(frozen=True)
class Duplicate:
    """Two or more migrations in one history that claim the same version."""

    version: int
    paths: tuple[Path, ...]


@dataclass(frozen=True)
class MissingPair:
    """A migration version is missing in one engine's history."""

    version: int
    directory: Path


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


def check_repository(root: Path) -> list[Unnumbered | Duplicate | MissingPair]:
    """Check every service's history under the repository root. Each service numbers its own."""
    histories = sorted(
        [
            *root.glob("crates/*/migrations"),
            *root.glob("apps/*/service/migrations"),
            *root.glob("host/service/migrations"),
            *root.glob("observations/service/migrations"),
            *root.glob("storage/service/migrations/*/"),
        ]
    )
    if not histories:
        raise NoHistoriesError
    problems: list[Unnumbered | Duplicate | MissingPair] = []
    for migrations in histories:
        if migrations.relative_to(root).as_posix() in PAIRED_HISTORIES:
            problems.extend(check_pair(migrations))
        else:
            problems.extend(check_numbers(migrations))
    return problems


def check_pair(root: Path) -> list[Unnumbered | Duplicate | MissingPair]:
    """Keep independent SQLx histories while requiring matching versions."""
    postgres, sqlite = root / "postgres", root / "sqlite"
    problems: list[Unnumbered | Duplicate | MissingPair] = [
        *check_numbers(postgres),
        *check_numbers(sqlite),
        *(Unnumbered(path) for path in sorted(root.glob("*.sql"))),
    ]
    if not problems:
        pg, local = ({int(p.name.partition("_")[0]) for p in engine.rglob("*.sql")} for engine in (postgres, sqlite))
        for engine, missing in ((sqlite, pg - local), (postgres, local - pg)):
            problems.extend(MissingPair(version, engine) for version in sorted(missing))
    return problems


def describe(problem: Unnumbered | Duplicate | MissingPair) -> str:
    """Say what is wrong in one line."""
    if isinstance(problem, Unnumbered):
        return f"Expected a numbered migration in its engine history (NNNN_description.sql): {problem.path}"
    if isinstance(problem, MissingPair):
        return f"Missing migration number {problem.version} in {problem.directory}"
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

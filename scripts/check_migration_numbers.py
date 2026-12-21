"""Reject duplicate SQLx versions in the PR checkout before building the services."""

import sys
from collections import defaultdict
from pathlib import Path


def check_numbers(migrations: Path):
    # Filament reserves one set of numbers across bundled and standalone files.
    versions = defaultdict(list)
    for path in sorted(migrations.rglob("*.sql")):
        prefix = path.name.partition("_")[0]
        try:
            version = int(prefix)
        except ValueError:
            yield f"Expected a numbered migration (NNNN_description.sql): {path}"
            continue
        versions[version].append(path)

    for version, paths in versions.items():
        if len(paths) > 1:
            yield f"Duplicate migration number {version}: " + ", ".join(map(str, paths))


if __name__ == "__main__":
    histories = sorted(Path("crates").glob("*/migrations"))
    if not histories:
        sys.exit("No migration directories found. Run from the repository root.")
    errors = []
    for migrations in histories:
        errors.extend(check_numbers(migrations))
    if errors:
        sys.exit("\n".join(errors))

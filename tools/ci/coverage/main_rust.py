"""Collect Main's workspace and SQLite passes independently, then combine their LLVM inputs."""

import argparse
import json
import sys
from collections.abc import Sequence
from pathlib import Path

from tools.ci import rust_owners as rust
from tools.ci.coverage.reports import entries
from tools.process import ToolError, exit_status, run

# Keep the original Cargo feature resolution. In particular Filament's SQLite
# pass selects only the service, not the library or Storage's registry feature.
SQLITE = {
    "machines": (*rust.OWNER_PACKAGES["printers"], rust.COMPOSITION),
    "filament": ("filament-service",),
    "host": rust.OWNER_PACKAGES["host"],
    "projects": rust.OWNER_PACKAGES["projects"],
    "production": rust.OWNER_PACKAGES["production"],
}


def inventory(inputs: tuple[list[Path], list[Path]]) -> str:
    """Record every map and profile so even a partially downloaded pass fails closed."""
    sizes = {f"{path.parent.name}/{path.name}": path.stat().st_size for files in inputs for path in files}
    return json.dumps(sizes, sort_keys=True)


def collect(engine: str, root: Path) -> None:
    packages = rust.workspace_packages()
    owners = rust.package_owners(packages)
    groups = rust.plan(packages)
    targets = [target for owner in rust.LINT_PACKAGES for target in groups[owner]]
    ids = {package["name"]: package["id"] for package in packages}
    scopes = {"postgres": tuple(owners)} if engine == "postgres" else SQLITE
    for name, scope in scopes.items():
        selected = {ids[package] for package in scope}
        expected = [target for target in targets if target[0] in selected]
        settings = {
            rust.OWNER_ENGINE_SETTINGS[owners[pkg]]: engine
            for pkg in scope
            if owners[pkg] in rust.OWNER_ENGINE_SETTINGS
        }
        flags = ["--workspace"] if engine == "postgres" else [flag for pkg in scope for flag in ("-p", pkg)]
        # cargo-llvm-cov 0.9.4 defaults to --tests (no nightly --doctests).
        command = ["cargo", "test", "--locked", "--tests", *flags]
        print(f"Main {name}: {settings}, {command}", flush=True)
        directory = root.resolve() / "passes" / name
        with rust.instrumented_tests(command, expected, directory) as (env, binaries):
            run(command, env={**env, **settings})
        profiles = {path.name for path in directory.glob("*.profraw")}
        entries(directory, profiles | {f"{index}.map" for index in range(len(binaries))})
    inputs = rust.llvm_inputs(root / "passes", list(scopes))
    (root / "inputs.json").write_text(inventory(inputs))


def report(root: Path) -> None:
    # Keep the downloads separate: flattening them could silently overwrite a pass.
    postgres = root.resolve() / "rust-inputs-postgres"
    sqlite = root.resolve() / "rust-inputs-sqlite"
    entries(root, {postgres.name, sqlite.name})
    pg_maps, pg_profiles = verified_inputs(postgres, ["postgres"])
    sqlite_maps, sqlite_profiles = verified_inputs(sqlite, list(SQLITE))
    rust.merge_profiles(root, pg_maps + sqlite_maps, pg_profiles + sqlite_profiles)


def verified_inputs(root: Path, passes: Sequence[str]) -> tuple[list[Path], list[Path]]:
    entries(root, {"passes", "inputs.json"})
    inputs = rust.llvm_inputs(root / "passes", passes)
    if (root / "inputs.json").read_text() != inventory(inputs):
        raise ToolError(f"Main {root.name}: LLVM inputs differ from the successful test job")
    return inputs


def main(argv: Sequence[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["postgres", "sqlite", "report"])
    parser.add_argument("directory", type=Path)
    args = parser.parse_args(argv)

    def execute() -> None:
        try:
            if args.action == "report":
                report(args.directory)
            else:
                collect(args.action, args.directory)
        except OSError as error:
            raise ToolError(str(error)) from error

    return exit_status(execute)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

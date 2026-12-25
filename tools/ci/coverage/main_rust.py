"""Collect Main's workspace, SQLite and plain Cargo jobs, then combine their LLVM inputs."""

import argparse
import json
import sys
from collections.abc import Iterator, Sequence
from contextlib import ExitStack
from pathlib import Path

from tools.ci import rust_owners as rust
from tools.ci.coverage.reports import entries
from tools.ci.rust_fixtures import fallback_control, job_rustfs
from tools.ci.rust_postgres import job_postgres
from tools.process import ToolError, exit_status, run_test

# Keep the original Cargo feature resolution. In particular Filament's SQLite
# pass selects only the service, not the library or Storage's registry feature.
SQLITE = {
    "machines": (*rust.OWNER_PACKAGES["printers"], rust.COMPOSITION),
    "filament": ("filament-service",),
    "host": rust.OWNER_PACKAGES["host"],
    "projects": rust.OWNER_PACKAGES["projects"],
    "production": rust.OWNER_PACKAGES["production"],
}
JOBS = {"postgres": ["postgres"], "sqlite": list(SQLITE), "fallback": ["fallback"]}


def inventory(inputs: tuple[list[Path], list[Path]]) -> str:
    """Record every map and profile so even a partially downloaded pass fails closed."""
    sizes = {f"{path.parent.name}/{path.name}": path.stat().st_size for files in inputs for path in files}
    return json.dumps(sizes, sort_keys=True)


def passes(engine: str) -> Iterator[tuple[str, list[str], list[rust.Target], dict[str, str]]]:
    packages = rust.workspace_packages()
    owners = rust.package_owners(packages)
    groups = rust.plan(packages)
    targets = [target for owner in rust.LINT_PACKAGES for target in groups[owner]]
    ids = {package["name"]: package["id"] for package in packages}
    if engine == "fallback":
        # Exercise the real local lifetime without adding another server to the workspace job.
        expected: list[rust.Target] = [(ids["test-support"], ("test",), name) for name in ("postgres", "rustfs")]
        yield "fallback", ["-p", "test-support", "--test", "postgres", "--test", "rustfs"], expected, {}
        return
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
        yield name, ["--tests", *flags], expected, settings


def collect(engine: str, root: Path) -> None:
    with fallback_control({}) if engine == "fallback" else job_postgres({}) as fixture:
        for name, flags, expected, settings in passes(engine):
            command = ["cargo", "test", "--locked", *flags]
            print(f"Main {name}: {settings}, {command}", flush=True)
            directory = root.resolve() / "passes" / name
            with rust.instrumented_tests(command, expected, directory) as (env, binaries), ExitStack() as stack:
                child = {**env, **settings, **fixture}
                if name in {"postgres", "projects"}:
                    child.update(stack.enter_context(job_rustfs({})))
                if status := run_test(command, env=child):
                    raise ToolError(f"Main {name}: cargo exited {status}")
            profiles = {path.name for path in directory.glob("*.profraw")}
            entries(directory, profiles | {f"{index}.map" for index in range(len(binaries))})
    inputs = rust.llvm_inputs(root / "passes", JOBS[engine])
    (root / "inputs.json").write_text(inventory(inputs))


def report(root: Path) -> None:
    # Keep the downloads separate: flattening them could silently overwrite a pass.
    entries(root, {f"rust-inputs-{job}" for job in JOBS})
    maps, profiles = [], []
    for job, names in JOBS.items():
        job_maps, job_profiles = verified_inputs(root.resolve() / f"rust-inputs-{job}", names)
        maps.extend(job_maps)
        profiles.extend(job_profiles)
    rust.merge_profiles(root, maps, profiles)


def verified_inputs(root: Path, passes: Sequence[str]) -> tuple[list[Path], list[Path]]:
    entries(root, {"passes", "inputs.json"})
    inputs = rust.llvm_inputs(root / "passes", passes)
    if (root / "inputs.json").read_text() != inventory(inputs):
        raise ToolError(f"Main {root.name}: LLVM inputs differ from the successful test job")
    return inputs


def main(argv: Sequence[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=[*JOBS, "report"])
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

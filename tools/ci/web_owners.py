"""Run an owner's Bun tests and publication build, or collect the cross-owner Workshop LCOV input."""

import re
import sys
import tempfile
from collections.abc import Iterator, Sequence
from dataclasses import dataclass
from pathlib import Path
from xml.parsers import expat

from tools.ci.rwx_results import report_file
from tools.process import ROOT, ToolError, exit_status, run

ELEMENT_PRELOAD = "shared/web/__tests__/setup.ts"
WORKSHOP_PRELOAD = "host/web/workshop/__tests__/setup.ts"
TEST_NAME = re.compile(r"[._](?:test|spec)\.(?:[cm]?[jt]s|[jt]sx)$")
IGNORED_DIRS = {"dist", "dist-release", "node_modules"}


@dataclass(frozen=True)
class Suite:
    name: str
    scopes: tuple[str, ...]
    preload: str
    build: tuple[str, ...] = ()
    allow_empty: bool = False

    @property
    def key(self) -> str:
        return f"web-{self.name.replace(' ', '-')}"


def app_suite(name: str, *, allow_empty: bool = False) -> Suite:
    workspace = f"apps/{name}/web"
    return Suite(name, (workspace,), ELEMENT_PRELOAD, ("bun", "run", "--cwd", workspace, "build"), allow_empty)


OWNERS = {
    "filament": app_suite("filament"),
    "help": app_suite("help"),
    "printers": app_suite("printers"),
    "projects": app_suite("projects"),
    "production": app_suite("production", allow_empty=True),
    "settings": app_suite("settings"),
    # Host and Shared ship through the separate composition and bare-host builds.
    "host": Suite("host", ("host/web/src",), ELEMENT_PRELOAD),
    "shared": Suite("shared", ("shared/web",), ELEMENT_PRELOAD),
}
RELEASE = Suite("release", ("host/web/workshop",), WORKSHOP_PRELOAD)
RELEASE_DOCUMENT = Suite("release document", ("host/web/release-document.test.ts",), ELEMENT_PRELOAD)


def _discover_tests(directory: Path) -> Iterator[Path]:
    for path in directory.iterdir():
        if path.is_dir() and path.name not in IGNORED_DIRS and not path.is_symlink():
            yield from _discover_tests(path)
        elif path.is_file() and TEST_NAME.search(path.name):
            yield path


def test_files(suite: Suite, root: Path) -> tuple[str, ...]:
    """Find the test inputs before invoking Bun; only Production can have no test files."""
    files: set[str] = set()
    for scope in suite.scopes:
        path = root / scope
        if path.is_dir():
            files.update(test.relative_to(root).as_posix() for test in _discover_tests(path))
        elif path.is_file():
            files.add(scope)
        else:
            raise ToolError(f"missing test scope {scope}")
    if not files and not suite.allow_empty:
        raise ToolError(f"no test files in {', '.join(suite.scopes)}")
    return tuple(sorted(files))


def bun_test_command(suite: Suite, files: Sequence[str], output: Path) -> tuple[str, ...]:
    return (
        "bun",
        "test",
        "--preload",
        f"./{suite.preload}",
        "--coverage-reporter=lcov",
        f"--coverage-dir={output}",
        "--reporter=junit",
        f"--reporter-outfile={output / 'junit.xml'}",
        # Unprefixed arguments are substring filters. A ./file path names the exact test.
        *(f"./{file}" for file in files),
    )


def _verify_test_run(files: Sequence[str], report: Path) -> None:
    if not report.is_file():
        raise ToolError(f"Bun produced no test report for {len(files)} selected files")
    parser = expat.ParserCreate()
    depth = 0
    executed = 0
    ran: set[str] = set()

    def start(tag: str, attributes: dict[str, str]) -> None:
        nonlocal depth, executed
        if depth == 0:
            if tag != "testsuites":
                raise ToolError("Bun test report has no testsuites root")
            executed = int(attributes["tests"]) - int(attributes["skipped"])
        elif depth == 1 and tag == "testsuite":
            ran.add(attributes["file"])
        depth += 1

    def end(_tag: str) -> None:
        nonlocal depth
        depth -= 1

    def refuse_dtd(name: str, _system: str | None, _public: str | None, _internal: int) -> None:
        raise ToolError(f"Bun test report must not declare a DTD: {name}")

    parser.StartElementHandler = start
    parser.EndElementHandler = end
    parser.StartDoctypeDeclHandler = refuse_dtd
    try:
        parser.Parse(report.read_bytes(), True)
    except (expat.ExpatError, KeyError, ValueError) as error:
        raise ToolError("Bun produced an invalid test report") from error
    selected = set(files)
    if ran != selected:
        raise ToolError(f"Bun test files differ from selection: {', '.join(sorted(selected ^ ran))}")
    if executed <= 0:
        raise ToolError(f"Bun ran no tests in {len(files)} selected files")


def _collect_coverage(suite: Suite, root: Path, captain: bool) -> bytes:
    files = test_files(suite, root)
    if not files:
        print(f"{suite.name}: no component tests yet; contributing an empty LCOV input")
        return b""
    # Collect in a fresh directory so a successful exit cannot reuse coverage from a previous run.
    with tempfile.TemporaryDirectory(prefix="prism3d-web-") as directory:
        output = Path(directory)
        junit = output / "junit.xml"
        try:
            run(bun_test_command(suite, files, output), cwd=root)
        except ToolError:
            # Keep the original failure, even if a failed run produced no usable JUnit.
            if captain:
                report_file("Bun", suite.key, junit, verify=lambda: _verify_test_run(files, junit))
            raise
        _verify_test_run(files, junit)
        if captain:
            report_file("Bun", suite.key, junit)
        report = output / "lcov.info"
        if not report.is_file() or not (content := report.read_bytes()):
            raise ToolError("Bun produced no LCOV input")
        return content


def _run_suite(suite: Suite, root: Path, captain: bool) -> bytes:
    try:
        coverage = _collect_coverage(suite, root, captain)
        if suite.build:
            run(suite.build, cwd=root)
        return coverage
    except (OSError, ToolError) as error:
        raise ToolError(f"{suite.name}: {error}") from error


def run_suites(suites: Sequence[Suite], coverage_dir: Path, root: Path = ROOT, *, captain: bool = False) -> None:
    """Write an input only after every test suite and any owner build succeeds."""
    coverage = b"\n".join(_run_suite(suite, root, captain) for suite in suites)
    try:
        directory = root / coverage_dir
        directory.mkdir(parents=True, exist_ok=True)
        (directory / "lcov.info").write_bytes(coverage)
    except OSError as error:
        raise ToolError(f"cannot write web LCOV input: {error}") from error


def main(argv: Sequence[str]) -> int:
    """Run from the repository root; relative output directories are rooted there."""
    captain = bool(argv and argv[-1] == "--captain")
    if captain:
        argv = argv[:-1]
    if len(argv) == 3 and argv[0] == "run" and argv[1] in OWNERS:
        return exit_status(lambda: run_suites((OWNERS[argv[1]],), Path(argv[2]), captain=captain))
    if len(argv) == 2 and argv[0] == "release":
        # The document test uses the element fixture, not the Workshop's release fixture.
        return exit_status(lambda: run_suites((RELEASE, RELEASE_DOCUMENT), Path(argv[1]), captain=captain))
    usage = "python3 -m tools.ci.web_owners"
    print(f"Usage: {usage} run {{{','.join(OWNERS)}}} COVERAGE_DIR | {usage} release COVERAGE_DIR", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

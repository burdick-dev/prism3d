"""Compare actual libtest and Nextest results without publishing test output."""

import json
import os
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.process import ToolError, run

CONFIG = Path(__file__).with_name("nextest.toml")
THREADS = "4"
Identity = tuple[str, str]
Results = dict[Identity, str]


@dataclass(frozen=True)
class Inventory:
    binaries: dict[Path, str]
    expected: Results


def inventory(text: str) -> Inventory:
    suites = json.loads(text)["rust-suites"]
    binaries = {Path(suite["binary-path"]).resolve(): key for key, suite in suites.items()}
    expected = {
        (key, name): "ignored" if case["ignored"] else "ok"
        for key, suite in suites.items()
        for name, case in suite["testcases"].items()
    }
    if not expected or len(binaries) != len(suites):
        raise ToolError("empty inventory or duplicate binary")
    return Inventory(binaries, expected)


def add(results: Results, key: Identity, status: str) -> None:
    if key in results:
        raise ToolError("duplicate result")
    results[key] = status


def cargo_list(log: str, plan: Inventory, root: Path) -> set[Identity]:
    cases: Results = {}
    suite = None
    for line in log.splitlines():
        if heading := re.fullmatch(r"\s*Running .* \((.+)\)", line):
            suite = plan.binaries[(root / heading[1]).resolve()]
        elif suite and (case := re.fullmatch(r"(.+): (test|benchmark)", line)):
            add(cases, (suite, case[1]), "listed")
    return set(cases)


def verify_discovery(test: list[str], plan: Inventory, env: dict[str, str], root: Path) -> None:
    # Merge descriptors to keep executable headers in order, including empty suites.
    for flags in ([], ["--ignored"]):
        command = [*test, "--", "--list", *flags]
        listing = subprocess.run(
            command, cwd=root, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True
        )
        expected = {key for key, status in plan.expected.items() if not flags or status == "ignored"}
        if listing.returncode or cargo_list(listing.stdout, plan, root) != expected:
            raise ToolError("Cargo discovery differs from Nextest")


def diagnostics(log: str, sources: set[str]) -> list[dict[str, str]]:
    """Publish only tracked Rust paths and a closed vocabulary, never a panic payload."""
    sites = set()
    for match in re.finditer(r"panicked at ([\w./-]+\.rs):(\d{1,6}:\d{1,6}):\s*([^\n]*)", log):
        path, position, message = match.groups()
        source = path if path in sources else "external"
        category = "panic"
        for token, label in (
            ("assertion", "assertion"),
            ("timed out", "timeout"),
            ("elapsed", "timeout"),
            ("too many clients", "connection-limit"),
            ("connection refused", "connection-refused"),
            ("unwrap", "unwrap"),
        ):
            if token in message.lower():
                category = label
                break
        sites.add((category, f"{source}:{position}"))
    return [{"category": category, "site": site} for category, site in sorted(sites)]


def cargo_results(log: str, plan: Inventory, root: Path) -> Results:
    """Use Cargo's executable headings to disambiguate same-named cases."""
    results: Results = {}
    suite = None
    for line in log.splitlines():
        if heading := re.fullmatch(r"\s*Running .* \((.+)\)", line):
            suite = plan.binaries[(root / heading[1]).resolve()]
        elif suite and (case := re.fullmatch(r"test (.+?) \.\.\. (ok|FAILED|ignored)(?:, .*)?", line)):
            add(results, (suite, case[1].removesuffix(" - should panic")), case[2])
        elif line.startswith("test result:") or line == "failures:":
            suite = None
    return results


def nextest_results(path: Path) -> tuple[Results, dict[Identity, float]]:
    """Native JUnit omits ignored tests and can include panic text even with output disabled."""
    results: Results = {}
    durations = {}
    for case in ET.parse(path).iter("testcase"):
        key = (case.attrib["classname"], case.attrib["name"])
        if case.find("skipped") is not None:
            raise ToolError("unexpected skipped case in JUnit")
        failed = case.find("failure") is not None or case.find("error") is not None
        add(results, key, "FAILED" if failed else "ok")
        durations[key] = float(case.attrib["time"])
    return results, durations


def write_case(group: ET.Element, key: Identity, status: str, seconds: float | None) -> None:
    case = ET.SubElement(group, "testcase", classname=key[0], name=key[1])
    if seconds is not None:
        case.set("time", str(seconds))
    if status != "ok":
        ET.SubElement(case, "failure" if status == "FAILED" else "skipped")


def write_junit(path: Path, actual: Results, durations: dict[Identity, float]) -> None:
    """Allow-list fields; no error details, stdout, stderr, properties or environment."""
    root = ET.Element("testsuites", tests=str(len(actual)))
    for suite in sorted({key[0] for key in actual}):
        cases = {key: status for key, status in actual.items() if key[0] == suite}
        group = ET.SubElement(root, "testsuite", name=suite, tests=str(len(cases)))
        group.set("failures", str(sum(status == "FAILED" for status in cases.values())))
        group.set("skipped", str(sum(status == "ignored" for status in cases.values())))
        for key, status in sorted(cases.items()):
            write_case(group, key, status, durations.get(key))
    ET.ElementTree(root).write(path, encoding="utf-8", xml_declaration=True)


def command(runner: str, flags: list[str]) -> list[str]:
    common = ["--locked", *flags, "--no-fail-fast"]
    if runner == "cargo":
        return ["cargo", "test", *common, "--", "--format", "pretty", "--test-threads", THREADS]
    return [
        "cargo",
        "nextest",
        "run",
        *common,
        "--test-threads",
        THREADS,
        "--profile",
        "ci",
        "--config-file",
        str(CONFIG),
        "--retries",
        "0",
        "--failure-output",
        "final",
    ]


def probe(root: Path) -> None:
    """Exercise a failing process, an ignored case and a known elapsed interval outside the repository."""
    (root / "Cargo.toml").write_text('[package]\nname = "probe"\nversion = "0.1.0"\nedition = "2024"\n')
    (root / "src").mkdir()
    (root / "src/lib.rs").write_text(
        "#[test] fn timed() { std::thread::sleep(std::time::Duration::from_millis(250)); }\n"
        "#[test] fn rejected() { assert_eq!(1, 2); }\n"
        "#[test] #[ignore] fn omitted() {}\n"
    )
    listing = run(["cargo", "nextest", "list", "--tests", "--message-format", "json"], cwd=root, capture=True)
    plan = inventory(listing.stdout)
    verify_discovery(["cargo", "test", "--locked", "--tests"], plan, dict(os.environ), root)
    cargo = run(command("cargo", ["--tests"]), cwd=root, capture=True, check=False)
    actual = cargo_results(cargo.stderr + cargo.stdout, plan, root)
    nextest = run(command("nextest", ["--tests"]), cwd=root, capture=True, check=False)
    cases, times = nextest_results(root / "target/nextest/ci/junit.xml")
    expected = {("probe", "timed"): "ok", ("probe", "rejected"): "FAILED"}
    if (cargo.returncode, nextest.returncode) != (101, 100) or cases != expected:
        raise ToolError("runner failure was not propagated")
    if actual != {**expected, ("probe", "omitted"): "ignored"} or times["probe", "timed"] < 0.249:
        raise ToolError("ignored case or duration mismatch")
    for result in (cargo, nextest):
        sites = diagnostics(result.stdout + result.stderr, {"src/lib.rs"})
        if sites != [{"category": "assertion", "site": "src/lib.rs:2:25"}]:
            raise ToolError("failure location mismatch")
    print("Disposable failure exits: Cargo 101, Nextest 100. Timed case (250 ms):", times["probe", "timed"])


def main(argv: Sequence[str]) -> int:
    if argv:
        return 2
    try:
        with TemporaryDirectory() as temp:
            probe(Path(temp))
    except (ToolError, OSError, KeyError, ValueError, ET.ParseError) as error:
        print("reporting probe failed:", type(error).__name__, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

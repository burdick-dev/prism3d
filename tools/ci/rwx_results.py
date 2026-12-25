"""Report completed tests to Captain on RWX. Never give Captain the test command or raw attachments."""

import hashlib
import json
import os
import re
import sys
from collections import Counter
from collections.abc import Callable, Sequence
from contextlib import suppress
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from tools.process import ROOT, ToolError, output, run

SCHEMA = "https://raw.githubusercontent.com/rwx-research/test-results-schema/main/v1.json"
LANGUAGES = {"Bun": "JavaScript", "Playwright": "JavaScript", "unittest": "Python"}
Document = dict[str, Any]


class InvalidResultsError(ToolError):
    """The report cannot represent one unambiguous execution."""


def document_from(text: str) -> Document:
    data = json.loads(text)
    if not isinstance(data, dict):
        raise InvalidResultsError
    return data


def case(framework: str, raw: Document) -> Document:
    """Allowlist identity and measurements, not derivedFrom (base64 originals), output or errors."""
    name = raw["name"]
    location = raw["location"]
    file = Path(location["file"])
    if not name or not file.name or file.is_absolute() or ".." in file.parts:
        raise InvalidResultsError
    if framework == "unittest":
        # xmlrunner can append subTest parameter values to the method name.
        name = name.split(" (", 1)[0].split(" [", 1)[0]
    source = raw["attempt"]
    kind = source["status"]["kind"]
    duration = source["durationInNanoseconds"]
    if kind not in {"successful", "failed", "skipped", "timedOut", "todo", "pended", "canceled"}:
        raise InvalidResultsError
    attempt: Document = {"status": {"kind": kind}, "durationInNanoseconds": duration}
    test = {"name": name, "location": {"file": file.as_posix()}, "attempt": attempt}
    if framework == "Playwright":
        project = source["meta"]["project"]
        attempt["meta"] = {"project": project}
        test["scope"] = project
    return test


def parse(framework: str, path: Path) -> Document:
    command = ["captain", "parse", "results", "--language", LANGUAGES[framework], "--framework", framework, str(path)]
    parsed = document_from(output(command))
    tests = [case(framework, test) for test in parsed["tests"]]
    if len(tests) != parsed["summary"]["tests"]:
        raise InvalidResultsError
    if framework in {"Bun", "unittest"}:
        # Bun emits the same unexpanded title for some test.each rows. Order is declaration order.
        rows: Counter[tuple[str, str]] = Counter()
        for test in tests:
            identity = test["location"]["file"], test["name"]
            rows[identity] += 1
            if rows[identity] > 1:
                test["name"] = f"{test['name']} [row {rows[identity]}]"
    return {"$schema": SCHEMA, "framework": {"language": LANGUAGES[framework], "kind": framework}, "tests": tests}


def identities(document: Document) -> set[tuple[str, str, str]]:
    tests = document["tests"]
    keys = {(t.get("scope", ""), t.get("location", {}).get("file", ""), t["name"]) for t in tests}
    if not tests or len(keys) != len(tests):
        raise InvalidResultsError
    return keys


def captain_env() -> dict[str, str]:
    """Captain requires git/clone's six RWX_GIT fields, even when the checkout used git fetch."""
    return {
        **os.environ,
        "RWX_GIT_REPOSITORY_NAME": "burdick-dev/prism3d",
        "RWX_GIT_REPOSITORY_URL": "https://github.com/burdick-dev/prism3d.git",
        "RWX_GIT_COMMIT_SHA": os.environ["REPORT_SHA"],
        "RWX_GIT_COMMIT_MESSAGE": os.environ["REPORT_SUBJECT"] or os.environ["REPORT_SHA"],
        "RWX_GIT_REF": f"refs/heads/{os.environ['REPORT_BRANCH']}",
        "RWX_GIT_REF_NAME": os.environ["REPORT_BRANCH"],
    }


def warn(suite: str, problem: str) -> None:
    message = f"Captain reporting for {suite}: {problem}"
    print(f"Warning: {message}", file=sys.stderr)
    if directory := os.environ.get("RWX_WARNINGS"):
        with suppress(OSError):
            (Path(directory) / f"captain-{suite}").write_text(message)


def publish(suite: str, path: Path) -> Document:
    destination = os.environ.get("RWX_TEST_RESULTS")
    if not (os.environ.get("RWX_TASK_ID") and destination):
        return document_from(output(["captain", "parse", "results", path]))
    # Captain moves the input and writes <suite>.json into RWX_TEST_RESULTS itself.
    # A file check, not the original command: Captain cannot rerun or forgive a test.
    target = Path(destination) / f"{suite}.json"
    if target.exists():
        raise InvalidResultsError
    # Captain always writes "View Captain results". Isolate that output so a second engine
    # or release invocation cannot replace the first suite's link in the task UI.
    links = path.parent / "links"
    links.mkdir()
    result = run(
        [
            "captain",
            "run",
            suite,
            "--command",
            "test -s results.json",
            "--test-results",
            path.name,
            "--retries-disabled",
            "--fail-on-duplicate-test-id",
            "--fail-on-upload-error",
            "--print-summary",
        ],
        cwd=path.parent,
        env={**captain_env(), "RWX_LINKS": str(links)},
        check=False,
    )
    if result.returncode:
        warn(suite, f"exited {result.returncode}")
    if destination_links := os.environ.get("RWX_LINKS"):
        original = links / "View Captain results"
        try:
            (Path(destination_links) / f"Captain {suite}").write_text(original.read_text())
        except OSError:
            warn(suite, "missing results link")
    return document_from(target.read_text())


def report(suite: str, load: Callable[[], Document]) -> None:
    """One fresh file per invocation. A cached task executes neither the tests nor this upload."""
    if not re.fullmatch("[a-z0-9-]+", suite):
        warn("unknown", "invalid suite ID")
        return
    try:
        document = load()
        keys = identities(document)
        with TemporaryDirectory() as temp:
            path = Path(temp) / "results.json"
            path.write_text(json.dumps(document))
            parsed = publish(f"prism3d-{suite}", path)
            if identities(parsed) != keys or parsed["summary"]["tests"] != len(keys):
                raise InvalidResultsError
            digest = hashlib.sha256(json.dumps(sorted(keys)).encode()).hexdigest()
            print(f"Captain {suite}: {len(keys)} tests; identity SHA-256 {digest}", flush=True)
    except (OSError, ToolError, ValueError, TypeError, KeyError, AttributeError) as error:
        # Parser diagnostics can include private input. Reporting never replaces the test exit status.
        warn(suite, f"unavailable ({type(error).__name__})")


def report_file(framework: str, suite: str, path: Path, *, verify: Callable[[], None] | None = None) -> None:
    def load() -> Document:
        if verify is not None:
            verify()
        return parse(framework, path)

    report(suite, load)


def main(argv: Sequence[str]) -> int:
    """Run a selected browser, release artifact or tooling command once with its file reporter."""
    if len(argv) < 3:
        return 2
    framework, suite, *command = argv
    with TemporaryDirectory() as temp:
        path = Path(temp) / "results.xml"
        cwd = ROOT
        env = dict(os.environ)
        if framework == "Playwright":
            if command[0] == "bunx":
                cwd /= "e2e"
            path = path.with_suffix(".json")
            env["PLAYWRIGHT_JSON_OUTPUT_NAME"] = str(path)
            command.append("--reporter=line,json")
        elif framework == "Bun":
            command.extend(["--reporter=junit", f"--reporter-outfile={path}"])
        elif framework == "unittest":
            # Tooling tests exercise the reporting failure paths. They must not publish anything themselves.
            env.pop("RWX_TEST_RESULTS", None)
            env.pop("RWX_WARNINGS", None)
            command = [
                "pipx",
                "run",
                "--spec=unittest-xml-reporting==3.2.0",
                "python",
                "-B",
                "-m",
                "xmlrunner",
                *command[4:],
                "--output-file",
                str(path),
            ]
        else:
            return 2
        result = run(command, env=env, cwd=cwd, check=False)
        report_file(framework, suite, path)
        return result.returncode


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

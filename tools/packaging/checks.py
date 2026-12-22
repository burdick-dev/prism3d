"""What every packaging check shares: typed problems, safe reads of parsed JSON, Compose and Helm renders."""

import json
import os
import signal
import subprocess
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from enum import Enum
from pathlib import Path
from types import FrameType

from tools.process import ROOT, ToolError, output, run

CHARTS = ROOT / "deploy" / "charts"


@dataclass(frozen=True)
class Problem:
    """One rule a package broke, and the service, value or path it broke it for."""

    rule: Enum
    subject: str = ""


class Findings:
    """Collects the rules that do not hold."""

    def __init__(self) -> None:
        self.problems: list[Problem] = []

    def expect(self, rule: Enum, holds: object, subject: str = "") -> None:
        if not holds:
            self.problems.append(Problem(rule, subject))


def require(label: str, problems: Sequence[Problem]) -> None:
    """Stop with one line per broken rule."""
    if problems:
        lines = [f"{label}: {p.rule.value}" + (f" ({p.subject})" if p.subject else "") for p in problems]
        raise ToolError("\n".join(lines))


def at(data: object, *path: str | int) -> object:
    """Follow keys and indexes into parsed JSON. A missing step is None, as in jq."""
    for step in path:
        if isinstance(step, int):
            if not isinstance(data, list) or not -len(data) <= step < len(data):
                return None
            data = data[step]
        else:
            if not isinstance(data, dict):
                return None
            data = data.get(step)
    return data


def mapping(data: object) -> dict[str, object]:
    return dict(data) if isinstance(data, dict) else {}


def sequence(data: object) -> list[object]:
    return list(data) if isinstance(data, list) else []


def keys(data: object) -> list[str]:
    return sorted(mapping(data))


def index(data: object, key: str = "name") -> dict[str, object]:
    """Key a list of objects by one of their fields, as jq's INDEX does."""
    return {str(at(item, key)): item for item in sequence(data)}


def field(items: object, key: str) -> list[object]:
    return [at(item, key) for item in sequence(items)]


def documents(text: str) -> list[object]:
    """Parse the JSON documents yq prints one after another for a multi-document render."""
    decoder = json.JSONDecoder()
    parsed: list[object] = []
    position = 0
    while position < len(text):
        if text[position].isspace():
            position += 1
            continue
        document, position = decoder.raw_decode(text, position)
        parsed.append(document)
    return parsed


def by_kind(rendered: Sequence[object]) -> dict[str, object]:
    return index(list(rendered), "kind")


def environment(changes: Mapping[str, str | None]) -> dict[str, str]:
    """The caller's environment with these variables set, or removed when None."""
    env = dict(os.environ)
    for name, value in changes.items():
        if value is None:
            env.pop(name, None)
        else:
            env[name] = value
    return env


def compose_config(arguments: Sequence[str | Path], env: Mapping[str, str]) -> object:
    """Render a Compose project without starting it. A refused project is a ToolError."""
    command = ["docker", "compose", "--env-file", "/dev/null", *arguments, "config", "--format", "json"]
    return json.loads(output(command, cwd=ROOT, env=env))


def succeeds(command: Sequence[str | Path], env: Mapping[str, str] | None = None, stdin: str | None = None) -> bool:
    """Whether a command exits zero, with its output discarded."""
    return run(command, cwd=ROOT, env=env, stdin=stdin, capture=True, check=False).returncode == 0


def helm_template(
    release: str, chart: Path, values: str, *, kube_version: str | None = None, values_file: str | None = None
) -> list[object]:
    """Render a chart and return its manifests as parsed JSON."""
    command: list[str | Path] = ["helm", "template", release, chart, "--set", values]
    if kube_version:
        command += ["--kube-version", kube_version]
    if values_file is not None:
        command += ["-f", "-"]
    manifests = run(command, cwd=ROOT, stdin=values_file, capture=True).stdout
    return documents(run(["yq", "-o=json", ".", "-"], stdin=manifests, capture=True).stdout)


def helm_refuses(release: str, chart: Path, values: str, *, kube_version: str | None = None) -> bool:
    command: list[str | Path] = ["helm", "template", release, chart, "--set", values]
    if kube_version:
        command += ["--kube-version", kube_version]
    return not succeeds(command)


def accepted(invalid: Sequence[str], refuses: Callable[[str], bool], rule: Enum) -> list[Problem]:
    """Each of these settings must be refused. One that renders is a problem."""
    return [Problem(rule, setting) for setting in invalid if not refuses(setting)]


def write_from(command: Sequence[str | Path], target: Path, env: Mapping[str, str] | None = None) -> None:
    """Save a command's raw output, such as a database dump, without decoding it."""
    with target.open("wb") as destination:
        result = subprocess.run([str(part) for part in command], cwd=ROOT, env=env, stdout=destination, check=False)
    if result.returncode != 0:
        raise ToolError(f"{command[0]} exited {result.returncode}")


def read_into(command: Sequence[str | Path], source: Path, env: Mapping[str, str] | None = None) -> None:
    """Feed a file's raw bytes to a command."""
    with source.open("rb") as origin:
        result = subprocess.run([str(part) for part in command], cwd=ROOT, env=env, stdin=origin, check=False)
    if result.returncode != 0:
        raise ToolError(f"{command[0]} exited {result.returncode}")


def exit_on_signals() -> None:
    """Turn an interrupt, hangup or termination into a normal exit so cleanup still runs."""

    def stop(_number: int, _frame: FrameType | None) -> None:
        raise SystemExit(1)

    for number in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(number, stop)

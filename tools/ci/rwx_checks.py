"""Run Repository's selected checks on RWX, including tool downloads and disposable Docker checks."""

import json
import os
import re
import sys
from collections.abc import Sequence
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.ci.changes import TOOL_JOBS, Selection
from tools.ci.check_inputs import CHECKS, LINT_CHECKS
from tools.process import ROOT, ToolError, exit_status, run
from tools.workflows import load

HELM_ARCHIVE = "helm-v3.19.4-linux-amd64.tar.gz"
HELM_SHA256 = "759c656fbd9c11e6a47784ecbeac6ad1eb16a9e76d202e51163ab78504848862"


def check_task(plan: Selection, job: str) -> dict[str, object]:
    """Keep independent checks on the tested checkout; only Bun consumers need the root install."""
    outputs = plan.outputs()
    env = {"CHECKS": outputs["checks"]}
    task: dict[str, object] = {
        "key": job,
        "use": "selection",
        "run": f"python3 -B -m tools.ci.rwx_checks {job}",
        "env": env,
        "outputs": {"filesystem": False},
    }
    if job == "lint":
        env["WEB_OWNERS"] = outputs["web-owners"]
        if plan.web or plan.checks & (LINT_CHECKS - {"workflows"}):
            task["use"] = "web-dependencies"
        if plan.checks & {"browser-tooling", "catalog-script", "api", "biome-config", "site"}:
            task["use"] = ["web-dependencies", "captain"]
        if "api" in plan.checks:
            env["HEAD_SHA"] = "${{ init.head-sha }}"
        task["docker"] = "workflows" in plan.checks
    elif job == "package":
        task["docker"] = True
    elif "python" in plan.checks:
        # Python tests inspect real Cargo metadata and package charts and Compose downloads.
        task["use"] = ["selection", "rust", "captain"]
        task["docker"] = True
    return task


def check_tasks(plan: Selection) -> list[dict[str, object]]:
    tasks = [check_task(plan, job) for job in sorted(plan.tool_jobs)]
    if "migrations" in plan.checks:
        tasks.append({"key": "migrations", "use": "selection", "run": "python3 -B -m tools.ci.migration_numbers"})
    if "docs" in plan.checks:
        tasks.append({"key": "docs", "use": "selection", "run": "python3 -B -m tools.ci.docs"})
    return tasks


def selected(condition: str, checks: set[str], *, web: bool) -> bool:
    """Accept only the Repository steps' check membership and nonempty web-owner guards."""
    matches = False
    for term in condition.split(" || "):
        if term == "env.WEB_OWNERS != '[]'":
            matches |= web
            continue
        guard = re.fullmatch(
            r"contains\(fromJSON\((?:needs\.changes\.outputs\.checks|env\.CHECKS)\), '([\w-]+)'\)", term
        )
        if guard is None or guard[1] not in CHECKS:
            raise ToolError(f"Unsupported Repository check condition: {term}")
        matches |= guard[1] in checks
    return matches


def prepare(job: str, checks: set[str], temp: Path, env: dict[str, str]) -> None:
    """Supply missing runner tools. The workflow handles ShellCheck and the pinned oasdiff itself."""
    python_tests = job == "scripts" and "python" in checks
    if python_tests or (job == "lint" and checks & {"api", "biome-config"}):
        run(["sudo", "apt-get", "update"])
        run(["sudo", "apt-get", "install", "-y", "--no-install-recommends", "pipx"])
    if python_tests or (job == "package" and checks & {"workshop-package", "filament-package", "project-storage"}):
        run(["curl", "-fsSL", f"https://get.helm.sh/{HELM_ARCHIVE}", "-o", HELM_ARCHIVE], cwd=temp)
        run(["sha256sum", "--check"], cwd=temp, stdin=f"{HELM_SHA256}  {HELM_ARCHIVE}\n")
        run(["tar", "-xzf", HELM_ARCHIVE, "linux-amd64/helm"], cwd=temp)
        env["PATH"] = f"{temp}/linux-amd64:{env['PATH']}"


def selected_steps(job: str, checks: set[str], web: bool) -> list[dict[str, str]]:
    steps = load(".github/workflows/repo.yml")["jobs"][job]["steps"]
    # Checkout and the root install already came from selection and web-dependencies.
    return [
        step
        for step in steps
        if "run" in step
        and step.get("if") != "steps.bun.outcome == 'success'"
        and selected(step.get("if", ""), checks, web=web)
    ]


def reported(script: str) -> str:
    """Decorate only test invocations in already-selected Repository steps, keeping their arguments."""

    def decorate(match: re.Match[str]) -> str:
        command, first = match.groups()
        framework = "Bun" if command == "bun test" else "unittest"
        key = re.sub("[^a-z0-9]+", "-", first.lower())
        return f"python3 -B -m tools.ci.rwx_results {framework} {framework.lower()}-{key} {command} {first}"

    return re.sub(r"^(bun test|python3 -B -m unittest) ([\w./-]+)", decorate, script, flags=re.MULTILINE)


def run_job(job: str) -> None:
    """Run each selected step in its own shell, keeping the workflow's pins and working directories."""
    if "CHECKS" not in os.environ or (job == "lint" and "WEB_OWNERS" not in os.environ):
        raise ToolError(f"Missing Repository selection for RWX task {job}")
    checks = set(json.loads(os.environ["CHECKS"]))
    web = bool(json.loads(os.environ.get("WEB_OWNERS", "[]")))
    chosen = selected_steps(job, checks, web)
    if not chosen:
        raise ToolError(f"No Repository steps for selected RWX task {job}")
    with TemporaryDirectory() as temp:
        env = {**os.environ, "RUNNER_TEMP": temp}
        prepare(job, checks, Path(temp), env)
        for step in chosen:
            print(step["name"], flush=True)
            command = ["bash", "-eo", "pipefail", "-c", reported(step["run"])]
            run(command, cwd=ROOT / step.get("working-directory", "."), env=env)


def main(argv: Sequence[str]) -> int:
    if len(argv) != 1 or argv[0] not in TOOL_JOBS:
        print("Usage: python3 -m tools.ci.rwx_checks scripts|lint|package", file=sys.stderr)
        return 2
    return exit_status(lambda: run_job(argv[0]))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

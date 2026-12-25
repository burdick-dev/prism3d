"""Run external commands and report expected failures without a traceback."""

import subprocess
import sys
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


class ToolError(Exception):
    """A check found a problem. The message is the one line a person needs."""


def run(
    command: Sequence[str | Path],
    *,
    cwd: Path | None = None,
    env: Mapping[str, str] | None = None,
    stdin: str | None = None,
    capture: bool = False,
    check: bool = True,
) -> subprocess.CompletedProcess[str]:
    """Run a command given as an argument list. A non-zero exit is a ToolError unless check is off."""
    result = subprocess.run(
        [str(part) for part in command],
        cwd=cwd,
        env=env,
        input=stdin,
        capture_output=capture,
        text=True,
        check=False,
    )
    if check and result.returncode != 0:
        detail = (result.stderr or "").strip()
        raise ToolError(f"{command[0]} exited {result.returncode}" + (f": {detail}" if detail else ""))
    return result


def output(command: Sequence[str | Path], *, cwd: Path | None = None, env: Mapping[str, str] | None = None) -> str:
    """Return what a command printed, or raise ToolError when it exits non-zero."""
    return run(command, cwd=cwd, env=env, capture=True).stdout


def tee(command: Sequence[str], env: Mapping[str, str]) -> tuple[int, list[str]]:
    """Preserve the order of a runner's stderr headers and stdout results without hiding live progress."""
    with subprocess.Popen(command, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as child:
        assert child.stdout is not None
        lines = []
        for line in child.stdout:
            sys.stdout.buffer.write(line)
            sys.stdout.buffer.flush()
            lines.append(line.decode(errors="replace").rstrip())
        return child.wait(), lines


def exit_status(task: Callable[[], None]) -> int:
    """Run a script's task and turn a ToolError into one line on stderr and a non-zero status."""
    try:
        task()
    except ToolError as failure:
        print(failure, file=sys.stderr)
        return 1
    return 0

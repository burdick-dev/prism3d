"""Bind advisory owner artifacts to the current plan without caching a coverage verdict."""

import fnmatch
import hashlib
import json
import sys
from collections.abc import Iterator, Sequence
from pathlib import Path

from tools.process import ToolError, exit_status, output

RECEIPT = "producer.json"


def fingerprint(task: dict[str, object], tree: Sequence[str]) -> str:
    """Hash the generated command, environment, profile and tracked inputs, not Git labels."""
    filters = task["filter"]
    assert isinstance(filters, list)
    # Only positive workspace paths are used by owner producers. RWX separately
    # keys inherited tool files and installed dependencies outside the Git tree.
    if any(pattern.startswith("!") for pattern in filters):
        raise ToolError("Owner receipts require inclusive input filters")
    definition = json.dumps(task, sort_keys=True).encode()
    digest = hashlib.sha256(definition)
    for entry in tree:
        _, path = entry.split("\t", 1)
        if any(fnmatch.fnmatchcase(path, pattern) or fnmatch.fnmatchcase(path, pattern + "/*") for pattern in filters):
            digest.update(b"\0" + entry.encode())
    return digest.hexdigest()


def bind_inputs(tasks: list[dict[str, object]]) -> None:
    """Selection runs on the full merge checkout, before RWX filters the workspace."""
    coverage = next((task for task in tasks if task["key"] == "coverage"), None)
    if coverage is None:
        return
    tree = output(["git", "ls-tree", "-r", "-z", "HEAD"]).split("\0")[:-1]
    checks = []
    for task in tasks:
        key = str(task["key"])
        if not key.startswith(("rust-", "web-")) or key == "rust-lint":
            continue
        identity = fingerprint(task, tree)
        folder = key.split("-", 1)[0] + "-inputs"
        variable = key.upper().replace("-", "_")
        command = "python3 -B -m tools.ci.rwx_evidence"
        task["run"] = f'set -eo pipefail\n{task["run"]}\n{command} record {identity} "$RWX_ARTIFACTS/{folder}"'
        checks.append(f'{command} verify {identity} "${{{variable}:?Missing {key} artifact}}"')
    coverage["run"] = "\n".join(["set -eo pipefail", *checks, str(coverage["run"])])


def raw_files(directory: Path) -> Iterator[Path]:
    """A producer can hand off regular files, never links out of its artifact."""
    if directory.is_symlink() or not directory.is_dir():
        raise ToolError(f"Missing producer output: {directory}")
    for path in directory.rglob("*"):
        if path.is_symlink():
            raise ToolError(f"Unexpected symlink in producer output: {path}")
        if path.is_dir() or path == directory / RECEIPT:
            continue
        if not path.is_file():
            raise ToolError(f"Expected a regular coverage input: {path}")
        yield path


def evidence(identity: str, directory: Path) -> str:
    """Hash every raw input before copying it into the fresh coverage job."""
    files = {}
    for path in raw_files(directory):
        with path.open("rb") as data:
            files[str(path.relative_to(directory))] = hashlib.file_digest(data, "sha256").hexdigest()
    if not files:
        raise ToolError(f"Empty producer output: {directory}")
    return json.dumps({"inputs": identity, "files": files}, sort_keys=True)


def check(action: str, identity: str, directory: Path) -> None:
    expected = evidence(identity, directory)
    receipt = directory / RECEIPT
    if action == "record":
        with receipt.open("x") as dest:
            dest.write(expected)
    elif action == "verify":
        if not receipt.is_file() or receipt.read_text() != expected:
            raise ToolError(f"Missing or mismatched owner receipt for {directory} ({identity})")
        print(f"Verified {directory.name} for {identity}")
    else:
        raise ToolError(f"Unknown evidence action: {action}")


if __name__ == "__main__":
    sys.exit(exit_status(lambda: check(sys.argv[1], sys.argv[2], Path(sys.argv[3]))))

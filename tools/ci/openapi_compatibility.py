"""Reject breaking changes to the public Filament and Spoolman REST v1 contracts."""

import argparse
import json
import sys
from collections.abc import Mapping, Sequence
from typing import TypedDict

from tools import process

OASDIFF_VERSION = "1.46.0"
CONTRACTS = ("v1.yaml", "spoolman/spoolman.yaml")
API = "apps/filament/service/api"
PRE_MOVE_API = "crates/filament-service/api"
# Unlike oasdiff's defaults, v1 protects deprecated paths and fields, optional
# response fields and headers, and the documented errors and defaults.
RULES = "tools/ci/openapi_compatibility_levels.txt"
HTTP_METHODS = ("get", "put", "post", "delete", "options", "head", "patch", "trace")


class Server(TypedDict):
    url: str


def server_urls(servers: Sequence[Server]) -> frozenset[str]:
    """Compare public URL templates, not server descriptions or list order."""
    return frozenset(server["url"] for server in servers)


def effective_servers(spec: str) -> dict[tuple[str, str], frozenset[str]]:
    """Index each operation by its nearest nonempty server declaration."""
    document = json.loads(process.output(["oasdiff", "flatten", "--allow-external-refs=false", spec]))
    root = server_urls(document.get("servers", ())) or frozenset(("/",))
    result: dict[tuple[str, str], frozenset[str]] = {}
    for path, item in document.get("paths", {}).items():
        if "$ref" in item:
            raise process.ToolError(f"{spec}: cannot verify server inheritance through path reference {path}")
        path_servers = server_urls(item.get("servers", ())) or root
        for method in HTTP_METHODS:
            if method in item:
                operation = item[method]
                result[path, method] = server_urls(operation.get("servers", ())) or path_servers
    return result


def removed_urls(
    base: Mapping[tuple[str, str], frozenset[str]],
    revision: Mapping[tuple[str, str], frozenset[str]],
) -> list[str]:
    """Report removed destinations only for surviving operations."""
    return [
        f"{method.upper()} {path}: {url}"
        for path, method in sorted(base.keys() & revision.keys())
        for url in sorted(base[path, method] - revision[path, method])
    ]


def compatible(base: str, revision: str) -> bool:
    """Check wire compatibility and preserve the public server URL."""
    source = ["--allow-external-refs=false", base, revision]
    result = process.run(
        ["oasdiff", "breaking", "--fail-on", "WARN", "--severity-levels", RULES, "--include-path-params", *source],
        check=False,
    )
    if result.returncode != 0:
        return False

    # `breaking` leaves server changes to callers, including overrides that
    # keep a root declaration but stop routing an existing operation there.
    removed = removed_urls(effective_servers(base), effective_servers(revision))
    if removed:
        print(f"{revision}: removed public server URLs:\n" + "\n".join(removed), file=sys.stderr)
        return False
    return True


def baseline(commit: str, contract: str) -> str:
    """Use the old root only for a base that predates the service move."""
    current = f"{commit}:{API}/{contract}"
    if process.run(["git", "cat-file", "-e", current], check=False).returncode == 0:
        return current
    return f"{commit}:{PRE_MOVE_API}/{contract}"


def compare(base: str) -> int:
    """Compare both working-tree contracts to the same locally available Git commit."""
    version = process.output(["oasdiff", "--version"]).strip()
    if version != f"oasdiff version {OASDIFF_VERSION}":
        raise process.ToolError(f"Expected oasdiff {OASDIFF_VERSION}; got {version!r}")

    commit = process.output(["git", "rev-parse", "--verify", "--end-of-options", f"{base}^{{commit}}"]).strip()
    failed = False
    for contract in CONTRACTS:
        revision = f"{API}/{contract}"
        print(f"Checking {revision} against {commit}", flush=True)
        failed |= not compatible(baseline(commit, contract), revision)
    return int(failed)


def main(argv: Sequence[str]) -> int:
    """Run the compatibility check from the root of the checkout."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True, help="Local Git commit or ref to compare against")
    args = parser.parse_args(argv)
    try:
        return compare(args.base)
    except FileNotFoundError as failure:
        print(f"Required compatibility tool not found: {failure.filename}", file=sys.stderr)
    except (process.ToolError, json.JSONDecodeError) as failure:
        print(failure, file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

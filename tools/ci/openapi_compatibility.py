"""Reject breaking changes to the public Filament and Spoolman REST v1 contracts."""

import argparse
import json
import sys
from collections.abc import Sequence

from tools import process

OASDIFF_VERSION = "1.46.0"
CONTRACTS = (
    "crates/filament-service/api/v1.yaml",
    "crates/filament-service/api/spoolman/spoolman.yaml",
)
# Unlike oasdiff's defaults, v1 protects deprecated paths and fields, optional
# response fields and headers, and the documented errors and defaults.
RULES = "tools/ci/openapi_compatibility_levels.txt"


def compatible(base: str, revision: str) -> bool:
    """Check wire compatibility and preserve the public server URL."""
    source = ["--allow-external-refs=false", base, revision]
    result = process.run(
        ["oasdiff", "breaking", "--fail-on", "WARN", "--severity-levels", RULES, "--include-path-params", *source],
        check=False,
    )
    if result.returncode != 0:
        return False

    # `breaking` leaves server changes to callers. These URLs are the public API version prefixes.
    diff = json.loads(process.output(["oasdiff", "diff", "--format", "json", *source]))
    removed = diff.get("servers", {}).get("deleted", [])
    if removed:
        print(f"{revision}: removed public server URL(s): {', '.join(removed)}", file=sys.stderr)
        return False
    return True


def compare(base: str) -> int:
    """Compare both working-tree contracts to the same locally available Git commit."""
    version = process.output(["oasdiff", "--version"]).strip()
    if version != f"oasdiff version {OASDIFF_VERSION}":
        raise process.ToolError(f"Expected oasdiff {OASDIFF_VERSION}; got {version!r}")

    commit = process.output(["git", "rev-parse", "--verify", "--end-of-options", f"{base}^{{commit}}"]).strip()
    failed = False
    for contract in CONTRACTS:
        print(f"Checking {contract} against {commit}", flush=True)
        failed |= not compatible(f"{commit}:{contract}", contract)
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

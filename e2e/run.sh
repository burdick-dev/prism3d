#!/bin/sh
# The workshop and every bundled app, with sign-in. Add spec files or other Playwright arguments to narrow it.
set -eu
cd "$(dirname "$0")/.."
exec python3 -m tools.e2e.sandbox bundled "$@"

#!/bin/sh
# The standalone Projects web build with the existing trusted identity contract.
set -eu
cd "$(dirname "$0")/.."
exec python3 -m tools.e2e.sandbox projects "$@"

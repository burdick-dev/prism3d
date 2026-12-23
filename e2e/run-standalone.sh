#!/bin/sh
# Filament on its own with a fresh database: the browser consumes the first setup code.
set -eu
cd "$(dirname "$0")/.."
exec python3 -m tools.e2e.sandbox standalone "$@"

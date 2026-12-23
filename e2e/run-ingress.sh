#!/bin/sh
# Filament as a Home Assistant App, behind a Supervisor fixture.
set -eu
cd "$(dirname "$0")/.."
exec python3 -m tools.e2e.sandbox ingress "$@"

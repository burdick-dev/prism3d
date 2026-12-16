#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname "$0")/.." && pwd)
export COMPOSE_PROJECT_NAME=prism3d-e2e
export COMPOSE_PROFILES=projects
cleanup() {
  docker compose -f "$root/compose.yaml" -f "$root/e2e/compose.yaml" down -v
}
trap cleanup EXIT
cd "$root"
docker compose -f compose.yaml -f e2e/compose.yaml up --build -d --wait
cd "$root/e2e"
bun install --frozen-lockfile
bunx playwright install chromium
bunx playwright test

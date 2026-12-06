#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
docker compose -f compose.yaml -f e2e/compose.yaml up --build -d --wait
status=0
(
  cd e2e
  bun install --frozen-lockfile
  bunx playwright install chromium
  bunx playwright test
) || status=$?
docker compose -f compose.yaml -f e2e/compose.yaml down -v
exit "$status"

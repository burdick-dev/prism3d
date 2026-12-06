#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
docker compose up --build -d --wait
status=0
(
  cd e2e
  bun install --frozen-lockfile
  bunx playwright install chromium
  bunx playwright test
) || status=$?
docker compose down -v
exit "$status"

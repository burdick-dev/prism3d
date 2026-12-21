#!/bin/sh
# Always use a fresh, isolated database: the browser consumes the first setup code.
set -eu
cd "$(dirname "$0")/.."
project="prism3d-filament-e2e-$$"
FILAMENT_STANDALONE_SESSION_KEY=$(openssl rand -base64 32)
export FILAMENT_STANDALONE_SESSION_KEY
export FILAMENT_STANDALONE_PORT=18080 FILAMENT_STANDALONE_PUBLIC_URL=http://localhost:18080
export FILAMENT_STANDALONE_PROVIDERS_FILE=''
export FILAMENT_STANDALONE_SETTINGS_KEY_REPLACE=false
compose() {
  docker compose --env-file /dev/null -p "$project" -f compose.filament.yaml -f e2e/standalone.yaml "$@"
}
if [ -n "$(compose ps -aq)" ]; then
  echo "Refusing to reuse an existing standalone sandbox" >&2
  exit 1
fi
trap 'compose down -v --timeout 2' EXIT
if [ -n "${FILAMENT_E2E_IMAGE:-}" ]; then
  # CI has already built this exact target for the bundled scenarios.
  docker tag "$FILAMENT_E2E_IMAGE" "$project-filament"
  compose up --no-build -d --wait
else
  compose up --build -d --wait
fi
FILAMENT_SETUP_CODE=$(compose logs --no-color filament | sed -nE 's/^.*Setup code: ([A-Z0-9-]+).*$/\1/p')
test "${#FILAMENT_SETUP_CODE}" -eq 14
export FILAMENT_SETUP_CODE
unset FILAMENT_E2E_IMAGE
(cd e2e && bunx playwright test -c standalone.config.ts)

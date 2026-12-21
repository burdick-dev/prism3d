#!/bin/sh
# From the repository root, after installing e2e dependencies and Chromium:
# [FILAMENT_E2E_IMAGE=local-image] sh e2e/run-ingress.sh
set -eu
cd "$(dirname "$0")/.."
project="prism3d-ingress-e2e-$$"
# Compose interpolates the base file before applying !reset in the overlay.
export FILAMENT_STANDALONE_SESSION_KEY=unused FILAMENT_STANDALONE_PORT=18080
export FILAMENT_STANDALONE_PROVIDERS_FILE='' FILAMENT_STANDALONE_SETTINGS_KEY_REPLACE=false
SUPERVISOR_TOKEN=$(openssl rand -hex 32)
export SUPERVISOR_TOKEN
compose() {
  docker compose --env-file /dev/null -p "$project" \
    -f compose.filament.yaml -f e2e/standalone.yaml -f e2e/ingress.yaml "$@"
}
existing=$(compose ps -aq)
if [ -n "$existing" ]; then
  echo "Refusing to reuse an existing ingress sandbox" >&2
  exit 1
fi
trap 'compose down -v --timeout 2' EXIT
if [ -n "${FILAMENT_E2E_IMAGE:-}" ]; then
  compose up --no-build -d --wait
else
  compose up --build -d --wait
fi
(
  unset SUPERVISOR_TOKEN FILAMENT_E2E_IMAGE
  cd e2e
  bunx playwright test -c ingress.config.ts
)

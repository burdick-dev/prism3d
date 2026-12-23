#!/bin/sh
# Exercises the standalone Projects web build with the existing trusted identity contract.
set -eu
cd "$(dirname "$0")"
project="prism3d-projects-e2e-$$"
export PROJECTS_E2E_PORT="${PROJECTS_E2E_PORT:-18085}"
PROJECTS_E2E_SESSION_KEY=$(openssl rand -base64 32)
export PROJECTS_E2E_SESSION_KEY
compose() {
  docker compose --env-file /dev/null -p "$project" -f projects-standalone.yaml "$@"
}
if [ -n "$(compose ps -aq)" ]; then
  echo "Refusing an existing Projects sandbox" >&2
  exit 1
fi
trap 'compose down -v --timeout 2' EXIT
compose up --build -d --wait
PROJECTS_SETUP_CODE=$(compose logs --no-color identity-host | sed -nE 's/^.*Setup code: ([A-Z0-9-]+).*$/\1/p')
test -n "$PROJECTS_SETUP_CODE"
export PROJECTS_SETUP_CODE
(
  unset PROJECTS_E2E_SESSION_KEY
  bunx playwright test -c projects-standalone.config.ts
)

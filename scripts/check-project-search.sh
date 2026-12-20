#!/bin/sh
# Check the bundled search boundary without building Projects or querying a search engine.
set -eu
root=$(CDPATH='' cd -- "$(dirname "$0")/.." && pwd)
project=prism3d-project-search-check-$$
override=$(mktemp)
trap 'rm -f "$override"' EXIT
# Use the Projects UID and mounts, but only the curl binary from the pinned storage image.
PROBE_IMAGE=$(docker compose --env-file /dev/null -f "$root/compose.yaml" config --images project-storage-init)
export PROBE_IMAGE
cat > "$override" <<'EOF'
services:
  projects:
    image: ${PROBE_IMAGE}
    user: "10001:999"
    entrypoint: ["sleep", "infinity"]
    healthcheck:
      disable: true
networks:
  project_search:
    internal: true
EOF
compose() {
  docker compose --env-file /dev/null -f "$root/compose.yaml" -f "$override" -p "$project" "$@"
}
compose config --format json | python3 -c '
import json, sys
services = json.load(sys.stdin)["services"]
search = services["searxng"]
if search.get("ports"):
    sys.exit("SearXNG must not publish a port")
for name, service in services.items():
    if name != "searxng":
        if set(search["networks"]).intersection(service.get("networks", {})):
            sys.exit(f"SearXNG must not share a network with {name}")
'
trap 'compose down -v -t 1; rm -f "$override"' EXIT
check_search() {
  compose up --no-build --wait --wait-timeout 60 -d searxng
  compose exec -T projects curl -fsS --max-time 5 \
    --unix-socket /run/project-search/searxng.sock http://localhost/healthz
}
compose up --no-build --no-deps -d projects
check_search
# Projects must also reconnect if search dies without cleaning up its socket.
compose kill -s SIGKILL searxng
check_search

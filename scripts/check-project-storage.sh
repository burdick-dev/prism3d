#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname "$0")/.." && pwd)
project=prism3d-project-storage-check-$$
override=$(mktemp)
compose() {
  docker compose --env-file /dev/null -f "$root/compose.yaml" -f "$override" -p "$project" "$@"
}
cleanup() {
  compose down -v -t 1
  rm -f "$override"
}
trap cleanup EXIT

# Exercise the real dependency graph and mounts without building the Projects app in scripts CI.
PROJECTS_PROBE_IMAGE=$(docker compose --env-file /dev/null -f "$root/compose.yaml" config --images project-storage-init)
export PROJECTS_PROBE_IMAGE
cat > "$override" <<'EOF'
services:
  projects:
    image: ${PROJECTS_PROBE_IMAGE}
    user: "10001:10001"
    entrypoint: ["/bin/sh", "-ec"]
    command:
      - |
        test -s "$$PROJECT_BUILTIN_S3_CREDENTIALS_DIR/access-key"
        test -s "$$PROJECT_STORAGE_SETTINGS_KEY_FILE"
        exec sleep infinity
    healthcheck:
      test: ["CMD", "true"]
    restart: "no"
  rustfs:
    restart: "no"
EOF

check_bucket() {
  # RustFS's authenticated health check waits for bootstrap, not just the S3 listener.
  compose up -d --no-build --wait --wait-timeout 60 "$@" projects rustfs
  # Expand these variables inside RustFS, not in the caller's shell.
  # shellcheck disable=SC2016
  compose exec -T rustfs sh -eu -c '
    test "$(stat -c %a "$(dirname "$RUSTFS_ACCESS_KEY_FILE")")" = 700
    test "$(stat -c %a "$RUSTFS_ACCESS_KEY_FILE")" = 600
    test "$(stat -c %a "$RUSTFS_SECRET_KEY_FILE")" = 600
    test -z "${RUSTFS_ACCESS_KEY+x}${RUSTFS_SECRET_KEY+x}"
    test ! -e /run/project-settings/credentials/key
    test "$(curl -s -o /dev/null -w "%{http_code}" http://127.0.0.1:9000/prism3d-projects)" = 403
    sha256sum "$RUSTFS_ACCESS_KEY_FILE" "$RUSTFS_SECRET_KEY_FILE"
  '
}

check_settings_key() {
  # Expand these variables inside the one-shot container.
  # shellcheck disable=SC2016
  compose run --rm -T --entrypoint /bin/sh project-storage-init -eu -c '
    key=/run/project-settings/credentials/key
    test "$(stat -c %a "$(dirname "$key")")" = 700
    test "$(stat -c %a "$key")" = 600
    test "$(stat -c %u "$key")" = 10001
    grep -qE "^[0-9a-f]{64}$" "$key"
    sha256sum "$key"
  '
}

# Keep the fingerprints local, and recreate both RustFS and its initializer.
before=$(check_bucket)
settings_before=$(check_settings_key)
compose rm -f project-storage-init
after=$(check_bucket --force-recreate)
settings_after=$(check_settings_key)
if [ "$before" != "$after" ] || [ "$settings_before" != "$settings_after" ]; then
  echo "Bundled Projects storage credentials changed after recreating the containers." >&2
  exit 1
fi

# Losing the independent Settings key must not silently replace it or prevent local storage startup.
# shellcheck disable=SC2016
compose run --rm -T --entrypoint /bin/sh project-storage-init -eu -c '
  key=/run/project-settings/credentials/key
  mv "$key" "$key.saved"
  sh /provision-project-storage.sh
  test ! -e "$key"
  mv "$key.saved" "$key"
'

container_state() {
  docker inspect --format '{{.State.Status}} {{.State.ExitCode}}' "$(compose ps -aq "$1")"
}

# Cold restart with a damaged pair: a failed init must not block Projects.
compose stop -t 1
compose rm -f project-storage-init projects rustfs
compose run --rm -T --entrypoint /bin/sh project-storage-init -ec '
  rm /run/project-storage/credentials/secret-key
'
compose up -d --no-build projects rustfs
compose exec -T projects true
compose up -d --no-build --no-deps --wait --wait-timeout 30 projects
if [ "$(container_state project-storage-init)" != "exited 1" ]; then
  echo "The initializer did not reject the incomplete credential pair." >&2
  exit 1
fi
if [ "$(container_state rustfs)" != "exited 1" ] ||
  ! compose logs rustfs | grep -q 'RUSTFS_SECRET_KEY_FILE points to an unreadable file'; then
  echo "RustFS did not fail closed on the missing credential." >&2
  exit 1
fi
remaining=$(compose run --rm -T --entrypoint /bin/sh project-storage-init -eu -c '
  test ! -e /run/project-storage/credentials/secret-key
  sha256sum /run/project-storage/credentials/access-key
')
if [ "$remaining" != "$(printf '%s\n' "$before" | sed -n '1p')" ] ||
  [ "$(check_settings_key)" != "$settings_before" ]; then
  echo "The initializer replaced a surviving key." >&2
  exit 1
fi
echo "Bundled Projects storage bootstrapped a private bucket and retained its keys. An incomplete pair blocked RustFS, not Projects."

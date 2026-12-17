#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname "$0")/.." && pwd)
project=prism3d-project-storage-check-$$
compose() {
  docker compose --env-file /dev/null -f "$root/compose.yaml" -p "$project" "$@"
}
cleanup() {
  compose down -v
}
trap cleanup EXIT

check_bucket() {
  # RustFS's authenticated health check waits for bootstrap, not just the S3 listener.
  compose up -d --wait --wait-timeout 60 "$@" rustfs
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
compose run --rm -T --entrypoint /bin/sh project-storage-init -eu -c '
  rm /run/project-settings/credentials/key
  sh /provision-project-storage.sh
  test ! -e /run/project-settings/credentials/key
'

# Damage only the disposable test volume. The initializer must not replace either key.
compose run --rm -T --entrypoint /bin/sh project-storage-init \
  -c 'rm /run/project-storage/credentials/secret-key'
if error=$(compose run --rm -T project-storage-init 2>&1); then
  echo "The initializer accepted an incomplete credential pair." >&2
  exit 1
fi
case "$error" in
  *"Bundled Projects storage credential files are incomplete."*) ;;
  *) printf '%s\n' "$error" >&2; exit 1 ;;
esac
# shellcheck disable=SC2016
remaining=$(compose exec -T rustfs sh -eu -c '
  test ! -e "$RUSTFS_SECRET_KEY_FILE"
  sha256sum "$RUSTFS_ACCESS_KEY_FILE"
')
if [ "$remaining" != "$(printf '%s\n' "$before" | sed -n '1p')" ]; then
  echo "The initializer replaced the surviving access key." >&2
  exit 1
fi
echo "Bundled Projects storage bootstrapped a private bucket, retained its credentials and separate Settings key, and did not replace lost keys."

#!/bin/sh
set -eu
umask 077

write_keys() {
  pending=$1
  shift
  for spec do
    hexdump -v -n "${spec#*:}" -e '1/1 "%02x"' /dev/urandom > "$pending/${spec%:*}" || return 1
  done
}

publish_keys() {
  pending=$1
  keys=$2
  shift 2
  # The runtime services read these files as UID 10001, not root.
  write_keys "$pending" "$@" && chown -R 10001:10001 "$pending" && mv -T "$pending" "$keys"
}

# Generate only for a new credential directory; an existing directory is never repaired.
provision_new() (
  keys=$1
  shift
  [ ! -d "$keys" ] || exit 0

  # Publish the whole directory so an interrupted first start leaves no partial credentials.
  pending=$(mktemp -d "${keys%/*}/.pending.XXXXXX") || exit 1
  trap 'rm -rf "$pending"' EXIT
  publish_keys "$pending" "$keys" "$@"
)

bundled=/run/project-storage/credentials
if ! provision_new "$bundled" access-key:16 secret-key:32 ||
  [ ! -s "$bundled/access-key" ] || [ ! -s "$bundled/secret-key" ]; then
  echo "Bundled Projects storage credential files are incomplete." >&2
  exit 1
fi

# RustFS never mounts this volume. A missing Settings key must not block bundled storage.
settings=/run/project-settings/credentials
if ! provision_new "$settings" key:32 || [ ! -s "$settings/key" ]; then
  echo "Projects storage Settings encryption key is unavailable." >&2
fi

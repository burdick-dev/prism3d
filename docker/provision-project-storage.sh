#!/bin/sh
set -eu
umask 077

provision() (
  keys=$1
  shift
  if [ -d "$keys" ]; then
    # Do not replace previously provisioned credentials if a file is lost.
    while [ "$#" -gt 0 ]; do
      [ -s "$keys/$1" ] || exit 1
      shift 2
    done
    exit 0
  fi

  # Publish the whole directory so an interrupted first start leaves no partial credentials.
  pending=$(mktemp -d "${keys%/*}/.pending.XXXXXX") || exit 1
  trap 'rm -rf "$pending"' EXIT
  while [ "$#" -gt 0 ]; do
    hexdump -v -n "$2" -e '1/1 "%02x"' /dev/urandom > "$pending/$1" || exit 1
    shift 2
  done
  # The runtime services read these files as UID 10001, not root.
  chown -R 10001:10001 "$pending" || exit 1
  mv -T "$pending" "$keys"
)

if ! provision /run/project-storage/credentials access-key 16 secret-key 32; then
  echo "Bundled Projects storage credential files are incomplete." >&2
  exit 1
fi

# RustFS never mounts this volume. A missing Settings key must not block bundled storage.
if ! provision /run/project-settings/credentials key 32; then
  echo "Projects storage Settings encryption key is unavailable." >&2
fi

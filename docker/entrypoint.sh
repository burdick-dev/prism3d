#!/bin/sh
set -eu
if [ -z "${PRISM3D_SESSION_KEY:-}" ]; then
  PRISM3D_SESSION_KEY=$(head -c 32 /dev/urandom | base64 | tr -d '\n')
  export PRISM3D_SESSION_KEY
fi
# The settings key seals saved AI provider keys (ADR 0027), so it must outlive the container:
# keep it on a volume. Made once, on the first start; an existing file is never replaced.
key_file=${PRISM3D_SETTINGS_KEY_FILE:-}
if [ -n "$key_file" ] && [ ! -e "$key_file" ]; then
  pending="$key_file.pending.$$"
  (umask 077 && od -An -v -tx1 -N32 /dev/urandom | tr -d ' \n' > "$pending")
  mv "$pending" "$key_file"
fi
exec prism3d

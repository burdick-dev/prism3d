#!/bin/sh
set -eu
if [ -z "${PRISM3D_SESSION_KEY:-}" ]; then
  PRISM3D_SESSION_KEY=$(head -c 32 /dev/urandom | base64 | tr -d '\n')
  export PRISM3D_SESSION_KEY
fi
exec prism3d

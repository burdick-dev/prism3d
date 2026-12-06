#!/bin/sh
set -eu
bun /opt/sandbox/server.ts &
mock=$!
i=0
until bun -e 'fetch("http://127.0.0.1:9090/health").then((response) => process.exit(response.ok ? 0 : 1)).catch(() => process.exit(1))'; do
  i=$((i + 1))
  if [ "$i" -gt 50 ]; then
    echo "mock api did not start" >&2
    kill "$mock" || true
    exit 1
  fi
  sleep 0.1
done
prism3d &
app=$!
trap 'kill "$app" "$mock"' TERM INT
wait "$app"

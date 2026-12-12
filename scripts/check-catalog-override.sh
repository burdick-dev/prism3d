#!/bin/sh
# Builds the Dockerfile's catalog stage with FILAMENT_CATALOG_REFERENCE naming a catalog other than
# the one docker/filament-catalog.Dockerfile pins, and checks that the stage fetched that one, so the
# build argument is known to reach the fetch. Run from the repository's root.
set -eu

pinned=$(sed -n 's/^FROM [^:]*:\([^@]*\)@.*/\1/p' docker/filament-catalog.Dockerfile)
other=2026.12.12.3
if [ "$pinned" = "$other" ]; then
  other=2026.12.12.2
fi

out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
docker buildx build --target catalog \
  --build-arg FILAMENT_CATALOG_REFERENCE="ghcr.io/burdick-dev/filament-catalog:$other" \
  --output type=local,dest="$out" .
fetched=$(jq -r .version "$out/catalog/manifest.json")
if [ "$fetched" != "$other" ]; then
  echo "the catalog stage fetched $fetched, not $other, which FILAMENT_CATALOG_REFERENCE named" >&2
  exit 1
fi
echo "the catalog stage fetched $other, which FILAMENT_CATALOG_REFERENCE named, not the pinned $pinned"

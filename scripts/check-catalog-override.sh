#!/bin/sh
# Builds the Dockerfile's catalog stage with FILAMENT_CATALOG_REFERENCE naming a catalog other than
# the one docker/filament-catalog.Dockerfile pins, and checks that the stage fetched that one, so the
# build argument is known to reach the fetch. Run from the repository's root.
#
# The catalog it names is 2026.12.12.3, a version 3 catalog that this Prism3D refuses, because a
# schema's first catalog has no other of its schema to name. So the stage must fail, refusing that
# reference by name; had the build argument not reached the fetch, it would have fetched, or
# refused, the pinned one instead.
set -eu

pinned=$(sed -n 's/^FROM \([^@]*\)@.*/\1/p' docker/filament-catalog.Dockerfile)
other=ghcr.io/burdick-dev/filament-catalog:2026.12.12.3

out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
if docker buildx build --target catalog --progress plain \
  --build-arg FILAMENT_CATALOG_REFERENCE="$other" \
  --output type=local,dest="$out/catalog" . > "$out/build.log" 2>&1; then
  fetched=$(jq -r .version "$out/catalog/catalog/manifest.json")
  echo "the catalog stage fetched $fetched, which this Prism3D should refuse, for $other" >&2
  exit 1
fi
if ! grep -F "$other is " "$out/build.log" | grep -Fq "this Prism3D reads only version"; then
  cat "$out/build.log" >&2
  echo "the catalog stage did not refuse $other, which FILAMENT_CATALOG_REFERENCE named" >&2
  exit 1
fi
echo "the catalog stage fetched $other, which FILAMENT_CATALOG_REFERENCE named, not the pinned $pinned, and refused its schema"

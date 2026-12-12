#!/bin/sh
# Pulls the filament catalog that burdick-dev/prism3d-filament-catalog publishes (ADR 0018) and
# writes what the filament service reads into <out-dir>: catalog.sqlite, unpacked, and the
# manifest.json that names its version, with the catalog's license and credits under licenses/.
#
#   fetch-catalog.sh <repository> <version> <out-dir>
#
# <version> is a tag such as `latest` or `2026.12.12.1`, or a manifest digest, `sha256:…`. The image
# build runs it with oras. It refuses any artifact but version 3 of the catalog, and any file whose
# sha256 is not the one the registry and the catalog's own manifest give it.
set -eu

repository=$1
version=$2
out=$3
artifact_type=application/vnd.burdick-dev.filament-catalog.v3

case $version in
  sha256:*) reference="$repository@$version" ;;
  *) reference="$repository:$version" ;;
esac

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

oras manifest fetch --output "$work/oci.json" "$reference"
found=$(jq -r '.artifactType // .config.mediaType' "$work/oci.json")
if [ "$found" != "$artifact_type" ]; then
  echo "$reference is $found, not $artifact_type; this Prism3D reads only version 3 of the catalog" >&2
  exit 1
fi

# The digest of the layer titled $1. oras checks each blob it fetches against its digest.
layer() {
  jq -er --arg title "$1" \
    '[.layers[] | select(.annotations["org.opencontainers.image.title"] == $title)] | if length == 1 then .[0].digest else error("expected one \($title)") end' \
    "$work/oci.json"
}

fetch() {
  digest=$(layer "$1")
  oras blob fetch --output "$work/$1" "$repository@$digest"
  echo "${digest#sha256:}  $work/$1" | sha256sum -c -
}

fetch manifest.json
fetch catalog.sqlite.gz
listed=$(jq -er '.files["catalog.sqlite.gz"]' "$work/manifest.json")
echo "$listed  $work/catalog.sqlite.gz" | sha256sum -c -
published=$(jq -er '.version' "$work/manifest.json")
case $version in
  latest | sha256:*) ;;
  *)
    if [ "$published" != "$version" ]; then
      echo "$reference names version $published in its manifest" >&2
      exit 1
    fi
    ;;
esac

mkdir -p "$out/licenses"
gunzip -c "$work/catalog.sqlite.gz" > "$out/catalog.sqlite"
cp "$work/manifest.json" "$out/manifest.json"
# The catalog is MIT; each source keeps its own license and asks to be credited where its data is
# shown. The service shows the same credit from the catalog's sources table.
jq -r '"The filament catalog, version \(.version), from https://github.com/burdick-dev/prism3d-filament-catalog, licensed under the \(.license) license.\n\n\(.attribution)\n\nSources:\n" + ([.sources[] | "- \(.name) (\(.license), \(.url)): \(.credit)"] | join("\n"))' \
  "$work/manifest.json" > "$out/licenses/filament-catalog.txt"
chmod 0644 "$out/catalog.sqlite" "$out/manifest.json" "$out/licenses/filament-catalog.txt"
echo "filament catalog $published from $reference"

#!/bin/sh
# Pulls the filament catalog that prism3d-app/prism3d-filament-catalog publishes (ADR 0018) and
# writes what the filament service reads into <out-dir>: catalog.sqlite.gz and the manifest.json
# that names its version and sha256, with the catalog's license and credits under licenses/. The
# service checks the file against the manifest again whenever it opens it.
#
#   fetch-catalog.sh <pin-file> <out-dir>
#
# The reference is the FROM line of <pin-file> (docker/filament-catalog.Dockerfile), or
# FILAMENT_CATALOG_REFERENCE when it is set and not empty. It is <repository>:<tag>,
# <repository>@sha256:… or both, <repository>:<tag>@sha256:…. With a digest, the manifest is fetched
# by its digest, and a tag must be the version the catalog's manifest names. The image build runs it
# with oras.
# It refuses any artifact but version 10 of the catalog, and any file whose sha256 is not the one
# the registry and the catalog's own manifest give it. The files are written to a new folder beside
# <out-dir>, which then takes <out-dir>'s place, so a catalog and its manifest are never mixed
# from two versions.
set -eu

pin=$1
out=${2%/}
reference=${FILAMENT_CATALOG_REFERENCE:-$(sed -n 's/^FROM //p' "$pin")}
if [ -z "$reference" ]; then
  echo "$pin has no FROM line, and FILAMENT_CATALOG_REFERENCE is not set" >&2
  exit 1
fi
# The registry moved; the pinned catalog's OCI media type did not.
artifact_type=application/vnd.burdick-dev.filament-catalog.v10

repository=${reference%%@*}
digest=
case $reference in
  *@*) digest=${reference#*@} ;;
esac
# A tag follows the last colon of the last path part; an earlier colon is a registry's port.
version=
case ${repository##*/} in
  *:*)
    version=${repository##*:}
    repository=${repository%:*}
    ;;
esac
if [ -n "$digest" ]; then
  by="$repository@$digest"
elif [ -n "$version" ]; then
  by="$repository:$version"
else
  echo "$reference names neither a tag nor a digest" >&2
  exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

oras manifest fetch --output "$work/oci.json" "$by"
found=$(jq -r '.artifactType // .config.mediaType' "$work/oci.json")
if [ "$found" != "$artifact_type" ]; then
  echo "$reference is $found, not $artifact_type; this Prism3D reads only version 10 of the catalog" >&2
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
  "" | latest) ;;
  *)
    if [ "$published" != "$version" ]; then
      echo "$reference names version $published in its manifest" >&2
      exit 1
    fi
    ;;
esac

next="$out.next.$$"
rm -rf "$next"
mkdir -p "$next/licenses"
cp "$work/catalog.sqlite.gz" "$work/manifest.json" "$next/"
# The catalog is MIT; each source keeps its own license and asks to be credited where its data is
# shown. The service shows the same credit from the catalog's sources table.
jq -r '"The filament catalog, version \(.version), from https://github.com/prism3d-app/prism3d-filament-catalog, licensed under the \(.license) license.\n\n\(.attribution)\n\nSources:\n" + ([.sources[] | "- \(.name) (\(.license), \(.url)): \(.credit)"] | join("\n"))' \
  "$work/manifest.json" > "$next/licenses/filament-catalog.txt"
chmod 0644 "$next/catalog.sqlite.gz" "$next/manifest.json" "$next/licenses/filament-catalog.txt"
if [ -e "$out" ]; then
  mv "$out" "$out.old.$$"
  mv "$next" "$out"
  rm -rf "$out.old.$$"
else
  mv "$next" "$out"
fi
echo "filament catalog $published from $reference"

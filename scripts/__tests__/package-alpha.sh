#!/usr/bin/env bash
# From the repository root: bash scripts/__tests__/package-alpha.sh [INPUT_ROOT]
set -euo pipefail
export LC_ALL=C
root=$(realpath -- "${1-.}")
mkdir -p target
tmp=$(mktemp -d target/package-alpha-test.XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
out="$tmp/downloads"
version=1.20.3-alpha.12
package=(bash scripts/package-alpha.sh)

reject() {
  if "${package[@]}" "$@" >"$tmp/log" 2>&1; then
    echo "Unexpected packaging success: $*" >&2
    exit 1
  fi
}

for invalid in v1.2.3-alpha.4 1.2.3 1.2.3-rc.1 01.2.3-alpha.4 1.2.3-alpha.04 "$version/extra"; do
  reject "$invalid" "$out" "$root"
done
reject "$version" "$out" "$tmp"
mkdir "$out"
touch "$out/.hidden"
reject "$version" "$out" "$root"
mv "$out/.hidden" "$tmp/"

# Check for edits to inputs and compare YAML before interpolation, including
# aliases, named volumes, escaped dollars and required operator placeholders.
inputs() {
  (cd "$root" && sha256sum compose*.yaml deploy/charts/*/{Chart,values}.yaml)
}
inputs >"$tmp/before"
PRISM3D_PUBLIC_URL=https://ambient.invalid "${package[@]}" "$version" "$out" "$root"
inputs >"$tmp/after"
cmp "$tmp/before" "$tmp/after"
(
  cd "$out"
  sha256sum -c SHA256SUMS
  sha256sum {filament,prism3d,prism3d-postgres}-"$version".tgz \
    {filament,prism3d}-compose-"$version".tar.gz >../expected
  cmp ../expected SHA256SUMS
)

unpack() {
  local archive=$1
  shift
  tar -tzf "$archive" | sort >"$tmp/contents"
  printf '%s\n' "$@" | sort >"$tmp/expected"
  diff -u "$tmp/expected" "$tmp/contents"
  tar -xzf "$archive" -C "$tmp"
}

unpack "$out/prism3d-$version.tgz" prism3d/{Chart.yaml,values.yaml,values.schema.json,Caddyfile,health.yaml} \
  prism3d/templates/{_health.tpl,_helpers.tpl,proxy.yaml,workshop.yaml}
unpack "$out/filament-$version.tgz" filament/{Chart.yaml,values.yaml,values.schema.json,Caddyfile} \
  filament/templates/{deployment.yaml,proxy.yaml}
unpack "$out/prism3d-postgres-$version.tgz" prism3d-postgres/{Chart.yaml,values.yaml,templates/database.yaml}
for chart in prism3d filament prism3d-postgres; do
  yq -o=json . "$tmp/$chart/Chart.yaml" | jq -e --arg version "$version" --arg name "$chart" '
    .name == $name and .version == $version and .appVersion == $version and
    .annotations["org.opencontainers.image.source"] == "https://github.com/burdick-dev/prism3d"
  ' >/dev/null
done

unpack "$out/prism3d-compose-$version.tar.gz" compose.yaml \
  compose.{external-db,no-projects,no-searxng,no-workflow,tailscale,telemetry,usb-camera}.yaml \
  deploy/charts/prism3d/{Caddyfile,health.yaml} deploy/container/provision-project-storage.sh deploy/container/searxng.template.yml
unpack "$out/filament-compose-$version.tar.gz" compose.filament{,.external-db}.yaml deploy/charts/filament/Caddyfile
for product in prism3d filament; do
  cmp "$tmp/$product/Caddyfile" "$root/deploy/charts/$product/Caddyfile"
  cmp "$tmp/deploy/charts/$product/Caddyfile" "$root/deploy/charts/$product/Caddyfile"
done

for file in "$tmp"/compose*.yaml; do
  case ${file##*/} in
    compose.yaml|compose.filament.yaml|compose.usb-camera.yaml)
      yq -o=json . "$root/${file##*/}" | jq -S 'del(.services[].build)' >"$tmp/expected"
      yq -o=json . "$file" | jq -S 'del(.services.prism3d.image, .services.filament.image, .services.projects.image)' >"$tmp/actual"
      diff -u "$tmp/expected" "$tmp/actual" ;;
    *) cmp "$file" "$root/${file##*/}" ;;
  esac
done

image=ghcr.io/burdick-dev/prism3d
[[ $(yq '.image' "$tmp/prism3d/values.yaml") == "$image:$version" ]]
[[ $(yq '.filamentImage' "$tmp/prism3d/values.yaml") == "$image-filament:$version" ]]
[[ $(yq '.projects.image' "$tmp/prism3d/values.yaml") == "$image-projects:$version" ]]
[[ $(yq '.image' "$tmp/filament/values.yaml") == "$image-filament:$version" ]]
[[ $(yq '.services.prism3d.image' "$tmp/compose.yaml") == "$image:$version" ]]
[[ $(yq '.services.projects.image' "$tmp/compose.yaml") == "$image-projects:$version" ]]
[[ $(yq '.services.filament.image' "$tmp/compose.yaml") == "$image-filament:$version" ]]
[[ $(yq '.services.filament.image' "$tmp/compose.filament.yaml") == "$image-filament:$version" ]]
[[ $(yq '.services.prism3d.image' "$tmp/compose.usb-camera.yaml") == "$image-usb:$version" ]]

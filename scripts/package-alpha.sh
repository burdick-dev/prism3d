#!/usr/bin/env bash
# Stage release downloads locally. Never build images or publish artifacts here.
set -euo pipefail
umask 077
export LC_ALL=C KUBECONFIG=/dev/null COPYFILE_DISABLE=1
unset TAR_OPTIONS

fail() {
  echo "package-alpha: $*" >&2
  exit 1
}

[[ $# == 2 || $# == 3 ]] || fail "usage: bash scripts/package-alpha.sh VERSION OUT_DIR [INPUT_ROOT]"
version=$1
number='(0|[1-9][0-9]*)'
[[ $version =~ ^$number\.$number\.$number-alpha\.[1-9][0-9]*$ && ${#version} -le 128 ]] ||
  fail "expected an alpha version such as 0.1.0-alpha.1"
root=$(realpath -- "${3-.}")
[[ -f $root/deploy/charts/prism3d/Chart.yaml ]] || fail "missing workshop chart under $root/deploy/charts"
[[ $(yq --version) == *mikefarah*yq*'version v4.'* ]] || fail "requires mikefarah/yq v4"

[[ -n $2 && ! -L $(realpath -ms -- "$2") ]] || fail "expected a private output directory"
mkdir -p -- "$2"
out=$(realpath -- "$2")
shopt -s dotglob nullglob
entries=("$out"/*)
(( ${#entries[@]} == 0 )) || fail "output directory must be empty: $out"
chmod 700 "$out"
work=$(mktemp -d "$out/.stage.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
dist=$work/dist
mkdir "$dist"

registry=ghcr.io/burdick-dev
export PRINTER="$registry/prism3d:$version" FILAMENT="$registry/prism3d-filament:$version"
export PROJECTS="$registry/prism3d-projects:$version" USB="$registry/prism3d-usb:$version"

# Copy individual files, never a checkout directory, local override or symlink.
stage_files() {
  local source=$1 dest=$2 file
  shift 2
  for file in "$@"; do
    [[ -s $source/$file && -f $source/$file && $(realpath -- "$source/$file") == "$source/$file" ]] ||
      fail "missing or unsafe packaging input: $source/$file"
    install -Dm644 "$source/$file" "$dest/$file"
  done
}

package_chart() {
  local name=$1 source=$2 values=$3 chart="$work/$1" archive="$dist/$1-$version.tgz"
  shift 3
  stage_files "$root/deploy/charts/$source" "$chart" Chart.yaml values.yaml "$@"
  yq -i '.annotations."org.opencontainers.image.source" = "https://github.com/burdick-dev/prism3d"' "$chart/Chart.yaml"
  case $name in
    prism3d)
      yq -i '.image = strenv(PRINTER) | .filamentImage = strenv(FILAMENT) |
        .projects.image = strenv(PROJECTS)' "$chart/values.yaml" ;;
    filament)
      yq -i '.image = strenv(FILAMENT)' "$chart/values.yaml" ;;
  esac
  helm package "$chart" --version "$version" --app-version "$version" --destination "$dist"
  [[ -f $archive ]] || fail "expected chart $archive"
  # Supply only site-specific values; exercise the image defaults from the archive.
  helm lint "$archive" --kube-version 1.33.0 --set "$values"
  helm template check "$archive" --kube-version 1.33.0 --set "$values" >/dev/null
}

site=publicUrl=https://check.invalid,existingSecret=check-auth
package_chart prism3d prism3d "$site,settingsKeySecret=check-settings,projects.settingsKeySecret=check-projects" \
  values.schema.json Caddyfile health.yaml templates/{_health.tpl,_helpers.tpl,proxy.yaml,workshop.yaml}
package_chart filament filament "$site" values.schema.json Caddyfile templates/{deployment.yaml,proxy.yaml}
package_chart prism3d-postgres postgres database=prism3d,existingSecret=check-db templates/database.yaml

# Render in isolation. Never serialize Compose's expanded configuration into a download.
check_compose() {
  local dir=$1 base=$2 overlay=$3
  shift 3
  local args=(-f "$dir/$base")
  [[ -z $overlay ]] || args+=(-f "$dir/$overlay")
  env -i PATH="$PATH" HOME="$HOME" DOCKER_HOST=unix:///nonexistent \
    PRISM3D_SESSION_KEY=check-workshop FILAMENT_STANDALONE_SESSION_KEY=check-filament \
    PRISM3D_DATABASE_URL=postgres://check.invalid/workshop \
    FILAMENT_STANDALONE_DATABASE_URL=postgres://check.invalid/filament \
    USB_CAMERA_DEVICE=/dev/video0 USB_CAMERA_GID=44 PRISM3D_OTLP_HOST=check.invalid \
    docker compose --env-file /dev/null -p check "${args[@]}" config --format json |
    jq -e --arg dir "$dir/" --args '
      .services |
      all(.[]; .build == null and .image != null) and
      ([to_entries[] | select(.value.ports) | .key] == [if .tailscale then "tailscale" else "proxy" end]) and
      all(.[].ports[]?; .host_ip == "127.0.0.1") and
      all(.[].volumes[]? | select(.type == "bind"); .source as $path |
        any($ARGS.positional[]; $dir + . == $path))
    ' "$@" >/dev/null || fail "invalid Compose bundle: $base $overlay"
}

package_compose() {
  local product=$1 base=$2 stage="$work/$1-compose" check="$work/$1-check" file
  local archive="$dist/$product-compose-$version.tar.gz"
  # Keep the local packager's user and group out of public downloads.
  local owner=(--owner=0 --group=0)
  if [[ $(tar --version) == bsdtar* ]]; then
    owner=(--uid 0 --gid 0)
  fi
  shift
  stage_files "$root" "$stage" "$@"
  if [[ $product == prism3d ]]; then
    yq -i 'del(.services.prism3d.build, .services.filament.build, .services.projects.build) |
      .services.prism3d.image = strenv(PRINTER) | .services.filament.image = strenv(FILAMENT) |
      .services.projects.image = strenv(PROJECTS)' "$stage/$base"
    yq -i 'del(.services.prism3d.build) | .services.prism3d.image = strenv(USB)' "$stage/compose.usb-camera.yaml"
  else
    yq -i 'del(.services.filament.build) | .services.filament.image = strenv(FILAMENT)' "$stage/$base"
  fi
  tar --numeric-owner "${owner[@]}" -czf "$archive" -C "$stage" "$@"
  mkdir "$check"
  tar -xzf "$archive" -C "$check"
  check_compose "$check" "$base" "" "$@"
  for file in "$@"; do
    if [[ $file == compose.*.yaml && $file != "$base" ]]; then
      check_compose "$check" "$base" "$file" "$@"
    fi
  done
}

package_compose prism3d compose.yaml \
  compose.{external-db,no-projects,no-searxng,no-workflow,tailscale,telemetry,usb-camera}.yaml \
  deploy/charts/prism3d/{Caddyfile,health.yaml} deploy/container/provision-project-storage.sh deploy/container/searxng.template.yml
package_compose filament compose.filament.yaml compose.filament.external-db.yaml deploy/charts/filament/Caddyfile

(cd "$dist" && sha256sum -- *.tgz *.tar.gz >SHA256SUMS)
mv "$dist"/* "$out/"

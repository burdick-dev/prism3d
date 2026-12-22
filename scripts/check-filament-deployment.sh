#!/bin/sh
# Render both deployments and exercise their shared ingress without starting a stack.
set -eu
cd "$(dirname "$0")/.."

compose() {
  docker compose --env-file /dev/null -f compose.filament.yaml "$@" config --format json
}

# A workshop key in the environment must never satisfy the standalone requirement.
unset COMPOSE_PROJECT_NAME FILAMENT_STANDALONE_PORT FILAMENT_STANDALONE_PUBLIC_URL FILAMENT_STANDALONE_PROVIDERS_FILE
unset FILAMENT_STANDALONE_SETTINGS_KEY_FILE FILAMENT_STANDALONE_SETTINGS_KEY_REPLACE
export FILAMENT_STANDALONE_SESSION_KEY='' PRISM3D_SESSION_KEY=workshop
export PRISM3D_SETTINGS_KEY_FILE=/workshop/key PRISM3D_SETTINGS_KEY_REPLACE=true
if compose >/dev/null 2>&1; then
  echo "Compose accepted a missing standalone session key" >&2
  exit 1
fi
FILAMENT_STANDALONE_SESSION_KEY=$(openssl rand -base64 32)
proxy_image=$(compose | jq -er '
  select(.name == "prism3d-filament" and .networks.database.internal) |
  .services |
  select(keys == ["filament", "postgres", "proxy"] and
    .postgres.volumes[0].source == "postgres_data" and
    (.postgres.ports == null and .filament.ports == null) and
    (.postgres.networks | keys == ["database"]) and (.proxy.networks | keys == ["default"]) and
    (.proxy.ports | length == 1 and .[0].host_ip == "127.0.0.1" and .[0].published == "18080") and
    .filament.build.target == "filament" and
    .filament.secrets == null and
    (.filament.environment | .FILAMENT_MODE == "standalone" and .FILAMENT_BIND == "0.0.0.0:8080" and
      .PRISM3D_PUBLIC_URL == "http://localhost:18080" and
      (has("PRISM3D_SETTINGS_KEY_FILE") | not) and .PRISM3D_SETTINGS_KEY_REPLACE == "false" and
      .PRISM3D_SESSION_KEY == env.FILAMENT_STANDALONE_SESSION_KEY)) |
  .proxy.image')

export PRISM3D_DATABASE_URL=postgres://workshop.example.org/prism3d
if FILAMENT_STANDALONE_DATABASE_URL='' compose -f compose.filament.external-db.yaml >/dev/null 2>&1; then
  echo "Standalone Filament accepted a missing dedicated database URL" >&2
  exit 1
fi
export FILAMENT_STANDALONE_DATABASE_URL=postgres://db.example.org/filament
compose -f compose.filament.external-db.yaml | jq -e '
  (.services | keys == ["filament","proxy"]) and .volumes.postgres_data == null and
  .services.filament.environment.DATABASE_URL == env.FILAMENT_STANDALONE_DATABASE_URL' >/dev/null

# Check the actual opt-in override from the guide, not a second example.
fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
override="$fixture/settings.yaml"
awk '/^# filament-settings.yaml$/ {copy=1} copy && /^```$/ {exit} copy' docs/guides/filament-standalone.md >"$override"
if compose -f "$override" >/dev/null 2>&1; then
  echo "Compose accepted a settings key override without a standalone file path" >&2
  exit 1
fi
export FILAMENT_STANDALONE_SETTINGS_KEY_FILE="$fixture/key"
openssl rand -hex 32 >"$fixture/key"
for replace in false true; do
  FILAMENT_STANDALONE_SETTINGS_KEY_REPLACE=$replace compose -f "$override" |
    jq -e --rawfile key "$fixture/key" --arg replace "$replace" '
      (tostring | contains($key | rtrimstr("\n")) | not) and
      .secrets["filament-settings-key"].file == env.FILAMENT_STANDALONE_SETTINGS_KEY_FILE and
      (.services | .postgres.secrets == null and .proxy.secrets == null and
        (.proxy.volumes | map(.target) == ["/etc/caddy/Caddyfile"]) and
        (.proxy.environment.PRISM3D_SETTINGS_KEY_FILE == null) and
        (.filament.secrets | map(.source) == ["filament-settings-key"]) and
        .filament.environment.PRISM3D_SETTINGS_KEY_FILE == "/run/secrets/filament-settings-key" and
        .filament.environment.PRISM3D_SETTINGS_KEY_REPLACE == $replace and
        .filament.environment.PRISM3D_SESSION_KEY == env.FILAMENT_STANDALONE_SESSION_KEY)' >/dev/null
done

values=image=prism3d-filament:local,publicUrl=https://filament.example.org,existingSecret=filament-auth
helm lint deploy/charts/filament --set "$values"
for invalid in mode=bundled publicUrl=http://insecure.test replicas=2; do
  if helm template sandbox deploy/charts/filament --set "$values,$invalid" >/dev/null 2>&1; then
    echo "Standalone Filament accepted $invalid" >&2
    exit 1
  fi
done
if helm template sandbox deploy/charts/filament --set "$values,settingsKeyReplace=true" >/dev/null 2>&1; then
  echo "Helm accepted replacement without a settings key Secret" >&2
  exit 1
fi
check_chart() {
  printf '%s\n' "$1" | helm template sandbox deploy/charts/filament --set "$values" -f - |
    yq -o=json '.' - |
    jq -se --rawfile policy deploy/charts/filament/Caddyfile --arg image "$proxy_image" --argjson options "$1" '
    INDEX(.kind) |
    .Deployment.spec.template.spec as $pod |
    ($pod.containers | INDEX(.name)) as $containers |
    ($containers.filament.env | INDEX(.name)) as $env |
    ($containers.filament.volumeMounts // [] | INDEX(.name)) as $mounts |
    ($pod.volumes | INDEX(.name)) as $volumes |
    .ConfigMap.data.Caddyfile == $policy and
    .Service.spec.type == "ClusterIP" and (.Service.spec.ports | map(.targetPort) == ["proxy"]) and
    ($containers | keys == ["filament", "proxy"]) and $containers.proxy.image == $image and
    ($containers.proxy.volumeMounts | map(.name) == ["ingress"]) and
    $containers.proxy.env == [{name:"FILAMENT_UPSTREAM", value:"127.0.0.1:8080"}] and
    $env.FILAMENT_BIND.value == "127.0.0.1:8080" and $env.FILAMENT_MODE.value == "standalone" and
    $env.PRISM3D_PUBLIC_URL.value == "https://filament.example.org" and
    $env.DATABASE_URL.valueFrom.secretKeyRef == {name:"filament-auth",key:"DATABASE_URL"} and
    $env.PRISM3D_SESSION_KEY.valueFrom.secretKeyRef == {name:"filament-auth",key:"PRISM3D_SESSION_KEY"} and
    (if $options.providersSecret then
      $volumes.providers.secret.secretName == $options.providersSecret and
      $mounts.providers.readOnly and $mounts.providers.mountPath == "/run/filament/providers" and
      $env.PRISM3D_PROVIDERS_FILE.value == "/run/filament/providers/providers.toml"
    else $env.PRISM3D_PROVIDERS_FILE == null and $mounts.providers == null end) and
    (if $options.settingsKeySecret then
      $volumes["settings-key"].secret == {secretName:$options.settingsKeySecret,items:[{key:"key",path:"key"}]} and
      $mounts["settings-key"].readOnly and $mounts["settings-key"].mountPath == "/run/filament/settings" and
      $env.PRISM3D_SETTINGS_KEY_FILE.value == "/run/filament/settings/key"
    else $env.PRISM3D_SETTINGS_KEY_FILE == null and $mounts["settings-key"] == null and
      $volumes["settings-key"] == null end) and
    (if $options.settingsKeyReplace then $env.PRISM3D_SETTINGS_KEY_REPLACE.value == "true"
    else $env.PRISM3D_SETTINGS_KEY_REPLACE == null end)' >/dev/null
}
check_chart '{}'
check_chart '{"providersSecret":"providers"}'
check_chart '{"settingsKeySecret":"filament-settings"}'
check_chart '{"providersSecret":"providers","settingsKeySecret":"filament-settings","settingsKeyReplace":true}'

# Echo what Filament would see, inside a single network-isolated Caddy container.
docker run --rm -i --network none -e FILAMENT_UPSTREAM=127.0.0.1:8080 \
  -v "$PWD/deploy/charts/filament/Caddyfile:/tmp/policy:ro" "$proxy_image" sh -seu <<'SH'
cp /tmp/policy /tmp/Caddyfile
cat >>/tmp/Caddyfile <<'EOF'

:8080 {
	respond "{header.X-Prism3D-Profile}|{header.X-Prism3D-Role}|{header.X-Prism3D-Other}|{header.X-Prism3D-Client-Address}|{header.X-Prism3D-Forwarded-For}|{header.Authorization}|{header.Cookie}"
}
EOF
caddy start --config /tmp/Caddyfile >/tmp/log 2>&1 || { cat /tmp/log; exit 1; }
check() {
  actual=$(wget -qO- --header 'X-Prism3D-Profile: forged' --header 'X-Prism3D-Role: admin' \
    --header 'X-Prism3D-Other: forged' --header 'X-Prism3D-Client-Address: forged' \
    --header 'X-Prism3D-Forwarded-For: forged' --header 'X-Forwarded-For: 192.0.2.1, 192.0.2.2' \
    --header 'Authorization: Bearer test' --header 'Cookie: prism3d_session=test' "http://127.0.0.1:8081$1")
  if [ "$actual" != "|||127.0.0.1|192.0.2.1, 192.0.2.2|Bearer test|$2" ]; then
    echo "Unexpected upstream headers on $1: $actual" >&2
    exit 1
  fi
}
for path in /login /filament /api/filament/clients /api/filament/spoolman/addresses; do
  check "$path" prism3d_session=test
done
for path in /api/filament/v1 /api/filament/v1/spools /spoolman /spoolman/api/v1/spool; do
  check "$path" ''
done
SH

#!/bin/sh
# Render both deployments and exercise their shared ingress without starting a stack.
set -eu
cd "$(dirname "$0")/.."

compose() {
  docker compose --env-file /dev/null -f compose.filament.yaml config --format json
}

# A workshop key in the environment must never satisfy the standalone requirement.
unset COMPOSE_PROJECT_NAME FILAMENT_STANDALONE_PORT FILAMENT_STANDALONE_PUBLIC_URL FILAMENT_STANDALONE_PROVIDERS_FILE
export FILAMENT_STANDALONE_SESSION_KEY='' PRISM3D_SESSION_KEY=workshop
if compose >/dev/null 2>&1; then
  echo "Compose accepted a missing standalone session key" >&2
  exit 1
fi
FILAMENT_STANDALONE_SESSION_KEY=$(openssl rand -base64 32)
proxy_image=$(compose | jq -er '
  select(.name == "prism3d-filament" and .networks.database.internal) |
  .services |
  select(keys == ["filament", "postgres", "proxy"] and
    (.postgres.ports == null and .filament.ports == null) and
    (.postgres.networks | keys == ["database"]) and (.proxy.networks | keys == ["default"]) and
    (.proxy.ports | length == 1 and .[0].host_ip == "127.0.0.1" and .[0].published == "18080") and
    .filament.build.target == "filament" and
    (.filament.environment | .FILAMENT_MODE == "standalone" and .FILAMENT_BIND == "0.0.0.0:8080" and
      .PRISM3D_PUBLIC_URL == "http://localhost:18080" and
      .PRISM3D_SESSION_KEY == env.FILAMENT_STANDALONE_SESSION_KEY)) |
  .proxy.image')

values=image=prism3d-filament:local,publicUrl=https://filament.example.org,existingSecret=filament-auth
helm lint docker/filament --set "$values"
helm template sandbox docker/filament --set "$values,providersSecret=providers" |
  yq -o=json '.' - |
  jq -se --rawfile policy docker/filament/Caddyfile --arg image "$proxy_image" '
    INDEX(.kind) |
    .Deployment.spec.template.spec as $pod |
    ($pod.containers | INDEX(.name)) as $containers |
    ($containers.filament.env | INDEX(.name)) as $env |
    .ConfigMap.data.Caddyfile == $policy and
    .Service.spec.type == "ClusterIP" and (.Service.spec.ports | map(.targetPort) == ["proxy"]) and
    ($pod.volumes | any(.secret.secretName == "providers")) and
    ($containers | keys == ["filament", "proxy"]) and $containers.proxy.image == $image and
    ($containers.proxy.env | any(.name == "FILAMENT_UPSTREAM" and .value == "127.0.0.1:8080")) and
    $env.FILAMENT_BIND.value == "127.0.0.1:8080" and $env.FILAMENT_MODE.value == "standalone" and
    $env.PRISM3D_PUBLIC_URL.value == "https://filament.example.org" and
    $env.DATABASE_URL.valueFrom.secretKeyRef == {name:"filament-auth",key:"DATABASE_URL"} and
    $env.PRISM3D_SESSION_KEY.valueFrom.secretKeyRef == {name:"filament-auth",key:"PRISM3D_SESSION_KEY"} and
    $env.PRISM3D_PROVIDERS_FILE.value == "/run/filament/providers/providers.toml"' >/dev/null

# Echo what Filament would see, inside a single network-isolated Caddy container.
docker run --rm -i --network none -e FILAMENT_UPSTREAM=127.0.0.1:8080 \
  -v "$PWD/docker/filament/Caddyfile:/tmp/policy:ro" "$proxy_image" sh -seu <<'SH'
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

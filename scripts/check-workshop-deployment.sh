#!/bin/sh
# Packaging contract only. No Kubernetes context or running workshop is needed.
set -eu
cd "$(dirname "$0")/.."
export PRISM3D_PUBLIC_URL=https://workshop.example.org
export PRISM3D_OTLP_HOST=collector.example.org:4318
compose() {
  docker compose --env-file /dev/null -p workshop-check -f compose.yaml "$@" config --format json
}

compose | jq -e '
  .networks.database.internal and
  (.services |
    [.[] | select(.ports) | .ports[].host_ip] == ["127.0.0.1"] and
    .proxy.ports[0].target == 8080 and
    .prism3d.scale == 1 and .prism3d.container_name == "workshop-check-prism3d-1" and
    .postgres.volumes[0].source == "postgres_data" and
    (.postgres.networks | keys == ["database"]) and
    (.proxy.networks | keys == ["default"]) and
    .filament.depends_on.prism3d.condition == "service_healthy" and
    .filament.environment.FILAMENT_MODE == "bundled" and
    ([.prism3d,.filament,.projects] | all(.environment.PRISM3D_PUBLIC_URL == env.PRISM3D_PUBLIC_URL
      and (.networks | has("database")))) and
    .telemetry == null)' >/dev/null
compose -f compose.no-workflow.yaml | jq -e '
  .volumes.project_staging == null and .services.projects != null and
  .services.projects.environment.PROJECT_STAGING_DIR == null and
  .services.proxy.environment.WORKFLOW_PROFILE == "without_workflow"' >/dev/null
compose -f compose.no-projects.yaml | jq -e '
  (.services | keys == ["filament", "postgres", "prism3d", "proxy"]) and
  (.volumes | keys == ["postgres_data", "prism3d_settings"]) and
  .services.proxy.environment == {PROJECTS_PROFILE:"without_projects",WORKFLOW_PROFILE:"without_workflow"}' >/dev/null
telemetry=$(compose -f compose.telemetry.yaml | jq -er '.services.telemetry.image')
export PRISM3D_DATABASE_URL=postgres://db.example.org/prism3d
export PRISM3D_SESSION_KEY
PRISM3D_SESSION_KEY=$(openssl rand -base64 32)
compose -f compose.external-db.yaml | jq -e '
  .services.postgres == null and .volumes.postgres_data == null and
  (.services | [.prism3d, .projects, .filament] | all(
    .environment.DATABASE_URL == env.PRISM3D_DATABASE_URL and .depends_on.postgres == null)) and
  .services.filament.depends_on.prism3d.condition == "service_healthy"' >/dev/null
compose -f compose.external-db.yaml -f compose.no-projects.yaml | jq -e '
  (.services | keys == ["filament", "prism3d", "proxy"])' >/dev/null

values="image=printer:alpha,filamentImage=filament:alpha,publicUrl=$PRISM3D_PUBLIC_URL,existingSecret=auth,settingsKeySecret=settings"
full="$values,projects.image=projects:alpha,projects.settingsKeySecret=project-settings"
helm lint --strict deploy/charts/prism3d --kube-version 1.33.0 --set "$full"
render() {
  helm template workshop deploy/charts/prism3d --kube-version 1.33.0 --set "$1" | yq -o=json '.' -
}
render "$full,providersSecret=identity,projects.storageSecret=s3,projects.connectorsSecret=connectors,otlpHost=$PRISM3D_OTLP_HOST" |
  jq -se --rawfile policy deploy/charts/prism3d/Caddyfile --rawfile health deploy/charts/prism3d/health.yaml --arg image "$telemetry" '
    INDEX(.kind) |
    .StatefulSet.spec.template.spec as $pod |
    ($pod.initContainers + $pod.containers | INDEX(.name)) as $c |
    .ConfigMap.data.Caddyfile == $policy and .ConfigMap.data["health.yaml"] == $health and
    .StatefulSet.spec.replicas == 1 and ($pod.automountServiceAccountToken == false) and
    .Service.spec.type == "ClusterIP" and [.Service.spec.ports[].targetPort] == ["proxy"] and
    .Service.spec.publishNotReadyAddresses and
    $c.proxy.readinessProbe.httpGet == {path:"/health",port:"proxy"} and
    $c.prism3d.command == ["prism3d"] and
    $c.prism3d.restartPolicy == "Always" and $c.prism3d.startupProbe.exec != null and
    $c.prism3d.image == "printer:alpha" and $c.projects.image == "projects:alpha" and
    $c.filament.image == "filament:alpha" and $c.telemetry.image == $image and
    ([$c.prism3d, $c.filament, $c.projects] | all(
      .readinessProbe.exec and (.env | INDEX(.name) |
        .DATABASE_URL.valueFrom.secretKeyRef == {name:"auth",key:"DATABASE_URL"} and
        .PRISM3D_PUBLIC_URL.value == env.PRISM3D_PUBLIC_URL))) and
    ($c.prism3d.env | INDEX(.name) | .PRISM3D_BIND.value == "127.0.0.1:8082" and
      .PRISM3D_SESSION_KEY.valueFrom.secretKeyRef.name == "auth") and
    ($c.filament.env | INDEX(.name) | .FILAMENT_BIND.value == "127.0.0.1:8083" and
      .FILAMENT_MODE.value == "bundled" and .PRISM3D_SESSION_KEY == null) and
    ($c.projects.env | INDEX(.name) | .PROJECT_BIND.value == "127.0.0.1:8084" and
      .PROJECT_S3_SECRET_ACCESS_KEY.valueFrom.secretKeyRef.name == "s3") and
    ($c.prism3d.volumeMounts | INDEX(.name) | .providers.readOnly and .staging.readOnly) and
    ($c.proxy.volumeMounts | map(.name) == ["ingress"]) and
    ($c.telemetry.env | INDEX(.name) | .PRISM3D_OTLP_HOST.value == env.PRISM3D_OTLP_HOST)' >/dev/null
render "$values,projects.enabled=false,workflow=false" |
  jq -se 'INDEX(.kind) | .StatefulSet.spec.template.spec |
    [.initContainers[].name, .containers[].name] == ["prism3d","filament","proxy"] and
    (.volumes | map(.name) == ["ingress","settings"]) and
    (.containers | INDEX(.name) | .proxy.env | INDEX(.name) |
      .PROJECTS_PROFILE.value == "without_projects" and .WORKFLOW_PROFILE.value == "without_workflow")' >/dev/null
render "$full,workflow=false" |
  jq -se 'INDEX(.kind) | .StatefulSet.spec.template.spec |
    [.initContainers[].name, .containers[].name] == ["prism3d","filament","projects","proxy"] and
    (.volumes | all(.name != "staging")) and
    (.containers | INDEX(.name) | .projects.env | INDEX(.name) | .PROJECT_STAGING_DIR == null)' >/dev/null

for invalid in replicas=2 projects.enabled=false publicUrl=http://insecure.test otlpHost=https://user@host mode=standalone; do
  if helm template workshop deploy/charts/prism3d --kube-version 1.33.0 --set "$full,$invalid" >/dev/null 2>&1; then
    echo "Workshop accepted $invalid" >&2
    exit 1
  fi
done
for product in prism3d filament; do
  helm lint --strict deploy/charts/postgres --set "database=$product,existingSecret=db"
  helm template local deploy/charts/postgres --set "database=$product,existingSecret=db" |
    yq -o=json '.' - | jq -se 'INDEX(.kind) |
      .Service.spec.clusterIP == "None" and .StatefulSet.spec.replicas == 1 and
      .StatefulSet.spec.volumeClaimTemplates[0].metadata.name == "data" and
      .Secret == null' >/dev/null
done
for profile in with without; do
  docker run --rm --network none --mount "type=bind,src=$PWD/deploy/charts/prism3d/Caddyfile,dst=/etc/caddy/Caddyfile,readonly" \
    -e "PROJECTS_PROFILE=${profile}_projects" -e "WORKFLOW_PROFILE=${profile}_workflow" \
    caddy:2-alpine caddy validate --config /etc/caddy/Caddyfile
done

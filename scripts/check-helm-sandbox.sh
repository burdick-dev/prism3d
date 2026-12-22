#!/bin/sh
# Explicit opt-in only. Never select an existing Kubernetes context.
set +x
set -eu
cd "$(dirname "$0")/.."
umask 077
if [ "$#" -ne 4 ] || [ "$1" != --create-kind ]; then
  echo "Usage: sh scripts/check-helm-sandbox.sh --create-kind PRISM3D_IMAGE FILAMENT_IMAGE PROJECTS_IMAGE" >&2
  exit 2
fi
shift
case "$(docker context inspect --format '{{.Endpoints.docker.Host}}')" in
  unix://*) ;;
  *) echo "Use a local Docker socket" >&2; exit 1 ;;
esac
export KIND_EXPERIMENTAL_PROVIDER=docker
unset HELM_KUBECONTEXT HELM_KUBEAPISERVER HELM_KUBETOKEN HELM_KUBECAFILE
for image in "$@"; do
  case "$image" in
    *:latest|*:|'') echo "Use local, explicit non-latest tags" >&2; exit 1 ;;
    *:*) docker image inspect -- "$image" >/dev/null ;;
    *) echo "Missing local image tag" >&2; exit 1 ;;
  esac
done
case "$(docker info --format '{{.Architecture}}')" in
  aarch64|arm64) platform=linux/arm64 ;;
  x86_64|amd64) platform=linux/amd64 ;;
  *) echo "Expected arm64 or amd64" >&2; exit 1 ;;
esac
name="prism3d-test-$(openssl rand -hex 8)"
tmp=$(mktemp -d)
export KUBECONFIG="$tmp/kubeconfig"
cleanup() {
  kind delete cluster --name "$name" --kubeconfig "$KUBECONFIG"
  rm -rf "$tmp"
}
trap cleanup EXIT
trap 'exit 1' INT TERM HUP
kind create cluster --name "$name" --kubeconfig "$KUBECONFIG" --wait 2m
test "$(kubectl config current-context)" = "kind-$name"
test "$(kubectl config view --minify -o jsonpath='{.clusters[0].cluster.server}')" = \
  "https://$(docker port "$name-control-plane" 6443/tcp)"
kubectl get nodes
# Import only the local architecture. A registry manifest may describe
# platforms whose layers were never downloaded by the local Docker engine.
docker save --platform "$platform" "$@" caddy:2-alpine postgres:17-alpine |
  docker exec -i "$name-control-plane" ctr --namespace=k8s.io images import --platform "$platform" - >/dev/null

database() {
  helm install "$1" deploy/charts/postgres -n "$product" --wait --timeout 2m \
    --set "database=$product,existingSecret=db,size=1Gi"
}

check_owner() {
  # Reproduce the gap between CREATE ROLE and ALTER DATABASE on a fresh claim.
  for owner in postgres "$product"; do
    kubectl -n "$product" exec db-original-0 -- psql -X -U postgres -d postgres \
      -v ON_ERROR_STOP=1 -c "ALTER DATABASE $product OWNER TO $owner"
    ready=False
    if [ "$owner" = "$product" ]; then ready=True; fi
    kubectl -n "$product" wait pod/db-original-0 --for="condition=Ready=$ready" --timeout=45s
  done
}

credentials() {
  password=$(openssl rand -hex 32)
  session=$(openssl rand -base64 32)
  printf 'APP_PASSWORD=%s\nPOSTGRES_PASSWORD=%s\n' "$password" "$(openssl rand -hex 32)" |
    kubectl -n "$product" create secret generic db --from-env-file=/dev/stdin
  for release in original restored; do
    printf 'DATABASE_URL=postgres://%s:%s@db-%s/%s\nPRISM3D_SESSION_KEY=%s\n' \
      "$product" "$password" "$release" "$product" "$session" |
      kubectl -n "$product" create secret generic "$release" --from-env-file=/dev/stdin
  done
  openssl rand -hex 32 | kubectl -n "$product" create secret generic settings --from-file=key=/dev/stdin
}

probe() {
  kubectl -n "$product" exec -i "$workload" -c filament -- sh -es -- "$product-test" "$1" <<'SH'
    case "$DATABASE_URL" in *@db-"$2"/*) ;; *) exit 1 ;; esac
    url="http://$1/api/filament/places"
    curl --retry 6 --retry-connrefused --max-time 5 -fsS "$url" | grep -q "Recovery dryer"
    status=$(curl -sS --max-time 5 -o /dev/null -w "%{http_code}" \
      -H "X-Prism3D-Role: admin" -H "X-Prism3D-Profile: aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee" \
      -H "Content-Type: application/json" -d "{}" "$url")
    test "$status" = 403
SH
}

check_ingress() {
  # Hold both apps before their listeners start. Keep their real probes, the
  # host, proxy and Service, then let each app recover in the same pod.
  kubectl -n prism3d scale statefulset/prism3d-test --replicas=0
  kubectl -n prism3d wait --for=delete "pod/$workload" --timeout=90s
  kubectl -n prism3d patch statefulset/prism3d-test --type=strategic -p '
    spec:
      replicas: 1
      template:
        spec:
          containers:
            - name: filament
              command: [sh, -ec, "until test -f /tmp/start; do sleep 1; done; exec filament-service"]
            - name: projects
              command: [sh, -ec, "until test -f /tmp/start; do sleep 1; done; exec project-service"]'
  kubectl -n prism3d wait --for=create "pod/$workload" --timeout=60s
  kubectl -n prism3d wait "pod/$workload" --timeout=90s \
    --for='jsonpath={.status.containerStatuses[?(@.name=="proxy")].ready}=true'
  kubectl -n prism3d wait "pod/$workload" --for=condition=Ready=False --timeout=5s
  kubectl -n prism3d exec -i "$workload" -c filament -- sh -es <<'SH'
    status() {
      actual=$(curl -sS --max-time 5 -o /dev/null -w "%{http_code}" \
        -H "X-Prism3D-Role: admin" -H "X-Prism3D-Profile: aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee" \
        "http://prism3d-test$1")
      test "$actual" = "$2" || { echo "$1: HTTP $actual, expected $2"; exit 1; }
    }
    status /login 200
    status /api/printers 200
    status /api/projects/library 401
    status /api/filament/places 502
    touch /tmp/start
SH
  kubectl -n prism3d wait "pod/$workload" --timeout=90s \
    --for='jsonpath={.status.containerStatuses[?(@.name=="filament")].ready}=true'
  probe restored
  kubectl -n prism3d exec "$workload" -c projects -- touch /tmp/start
  kubectl -n prism3d wait "pod/$workload" --for=condition=Ready --timeout=90s
  probe restored
}

check() (
  product=$1
  kubectl create namespace "$product"
  credentials
  database original
  check_owner
  values="existingSecret=original,settingsKeySecret=settings,publicUrl=https://$product.example.org"
  if [ "$product" = prism3d ]; then
    openssl rand -hex 32 | kubectl -n "$product" create secret generic storage --from-file=key=/dev/stdin
    values="$values,image=$2,filamentImage=$3,projects.image=$4,projects.settingsKeySecret=storage"
    workload=prism3d-test-0
    expected='t|t'
  else
    values="$values,image=$3"
    workload=deployment/filament-test
    expected='f|f'
  fi
  helm install test "deploy/charts/$product" -n "$product" --set "$values" --wait --timeout 3m
  schema=$(kubectl -n "$product" exec db-original-0 -- psql -X -U "$product" -d "$product" -Atc \
    "select to_regclass('printers') is not null, to_regclass('_project_migrations') is not null")
  test "$schema" = "$expected"
  kubectl -n "$product" exec db-original-0 -- psql -X -U "$product" -d "$product" -v ON_ERROR_STOP=1 -c \
    "insert into places(id,kind,name) values(gen_random_uuid(),'dryer','Recovery dryer')"
  probe original
  helm upgrade test "deploy/charts/$product" -n "$product" --reuse-values \
    --set "publicUrl=https://new-$product.example.org" --wait --timeout 3m
  probe original
  database restored
  # Only synthetic records. No dump, key or session value goes into Helm values.
  kubectl -n "$product" exec db-original-0 -- pg_dump -U "$product" -d "$product" -Fc >"$tmp/stock"
  kubectl -n "$product" exec -i db-restored-0 -- pg_restore -U "$product" -d "$product" \
    --no-owner --no-acl --exit-on-error <"$tmp/stock"
  helm upgrade test "deploy/charts/$product" -n "$product" --reuse-values \
    --set existingSecret=restored --wait --timeout 3m
  probe restored
  if [ "$product" = prism3d ]; then check_ingress; fi
  echo "$product: clean install, upgrade, restore and access checks passed"
)
check prism3d "$@"
check filament "$@"

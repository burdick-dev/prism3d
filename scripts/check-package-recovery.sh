#!/bin/sh
# Exercise the two Compose packages, not a running installation. Use --images
# only for local builds of this checkout's prism3d and filament targets.
set +x
set -eu
cd "$(dirname "$0")/.."
umask 077

fail() {
  echo "$*" >&2
  exit 1
}

if [ "$#" -eq 0 ]; then
  build=--build
elif [ "$#" -eq 3 ] && [ "$1" = --images ]; then
  build=--no-build
  workshop_image=$2
  filament_image=$3
else
  fail "Usage: sh scripts/check-package-recovery.sh [--images PRISM3D_IMAGE FILAMENT_IMAGE]"
fi

endpoint=$(docker context inspect --format '{{.Endpoints.docker.Host}}')
case "$endpoint" in
  unix://*) ;;
  *) fail "Package recovery requires a local Docker socket" ;;
esac

# Keep the local engine and its registry login, not ambient Compose profiles,
# catalog overrides, providers, settings keys, database URLs or project names.
engine() {
  env -i PATH="$PATH" HOME="$HOME" TMPDIR="${TMPDIR:-/tmp}" DOCKER_HOST="$endpoint" \
    FILAMENT_STANDALONE_SESSION_KEY="$session" PRISM3D_SESSION_KEY="$session" docker "$@"
}

compose() {
  set -- -f "$tmp/private.yaml" "$@"
  if [ "$product" = workshop ]; then
    set -- -f compose.yaml -f compose.no-projects.yaml "$@"
  else
    set -- -f compose.filament.yaml "$@"
  fi
  engine compose --env-file /dev/null -p "$project" "$@"
}

cleanup() {
  result=$?
  if [ "$active" = yes ]; then
    compose down -v --rmi local -t 5 || result=1
  fi
  rm -f "$tmp/private.yaml" "$tmp/history.sql" "$tmp/row" "$tmp/stock.dump"
  rmdir "$tmp"
  exit "$result"
}

preflight() {
  compose config --format json | jq -e --arg project "$project" --arg db "$db" '
    .name == $project and
    (.services | keys == (if $db == "prism3d" then ["filament","postgres","prism3d","proxy"]
                          else ["filament","postgres","proxy"] end)) and
    all(.services[]; (.ports | length) == 0 and .network_mode == null) and
    .networks.default.internal and
    all(.networks[], .volumes[]; (.external | not) and (.name | startswith($project + "_"))) and
    any(.services.postgres.volumes[]; .type == "volume" and .source == "postgres_data"
        and .target == "/var/lib/postgresql/data") and
    all(.services.filament, (.services.prism3d // empty);
        .image == null and .environment.DATABASE_URL == ("postgres://" + $db + "@postgres/" + $db))
  ' >/dev/null || fail "$product: expected an isolated Compose package with persistent Postgres"
  containers=$(compose ps -aq)
  volumes=$(engine volume ls -q --filter "name=^${project}_")
  networks=$(engine network ls -q --filter "name=^${project}_")
  images=$(engine image ls -q --filter "reference=$project-*")
  [ -z "$containers$volumes$networks$images" ] || fail "Refusing to reuse $project"
}

psql() {
  compose exec -T postgres psql -XqAt -v ON_ERROR_STOP=1 -U "$db" -d "$@"
}

stop_apps() {
  if [ "$product" = workshop ]; then
    compose stop -t 5 proxy filament prism3d
  else
    compose stop -t 5 proxy filament
  fi
}

# Keep the previous database intact. The unmodified package URL will now
# connect to a newly created, empty database on this fixture's server.
empty_database() {
  psql postgres -c "ALTER DATABASE $db RENAME TO $1" -c "CREATE DATABASE $db TEMPLATE template0"
}

seed_baseline() {
  # Reuse the table definition and just the baseline record from the real
  # SQLx runner. Never roll back DDL or erase migrations from a current DB.
  compose exec -T postgres pg_dump -U "$db" -s -t "$history" "$db" >"$tmp/history.sql"
  digest=$(openssl dgst -sha384 -r "$baseline")
  psql "$db" -c "COPY (SELECT * FROM $history WHERE version = $version AND success
    AND encode(checksum, 'hex') = '${digest%% *}') TO STDOUT" >"$tmp/row"
  [ -s "$tmp/row" ] || fail "$product: the image did not apply this checkout's $baseline"
  empty_database clean_install
  psql "$db" <"$tmp/history.sql"
  psql "$db" -1 -f - <"$baseline"
  psql "$db" -c "COPY $history FROM STDIN" <"$tmp/row"
  psql "$db" <<'SQL'
WITH shelf AS (
  INSERT INTO places (id, kind, name) VALUES (gen_random_uuid(), 'shelf', 'Recovery shelf')
  RETURNING id
)
INSERT INTO spools (id, place_id, remaining_weight_grams) SELECT gen_random_uuid(), id, 417 FROM shelf;
SQL
}

places() {
  compose exec -T filament curl -q --noproxy '*' -sS --max-time 10 "$@" \
    "http://proxy:$port/api/filament/places"
}

denied() {
  status=$(places -o /dev/null -w '%{http_code}' -H 'Content-Type: application/json' \
    -d '{"kind":"shelf","name":"Guest write"}' "$@")
  [ "$status" = 403 ] || fail "$product: expected a forbidden write, got HTTP $status"
}

verify() {
  schema=$(psql "$db" -c "SELECT to_regclass('printers') IS NOT NULL,
    to_regclass('_sqlx_migrations') IS NOT NULL, EXISTS (SELECT FROM _filament_migrations WHERE version = 0)")
  case "$product:$schema" in
    'workshop:t|t|f'|'standalone:f|f|t') ;;
    *) fail "$product: wrong database schema after $1" ;;
  esac
  denied
  denied -H 'X-Prism3D-Role: admin' -H 'X-Prism3D-Profile: aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee'
  stock=$(places -f)
  if [ "$1" = fresh ]; then
    printf '%s\n' "$stock" | jq -e '.places == [] and .not_placed == []' >/dev/null ||
      fail "$product: expected an empty inventory"
  else
    # 0001_spools backfills starting weight, 0017 and 0022 assign label codes.
    labels=$(printf '%s\n' "$stock" | jq -er '
      .places | select(length == 1) | .[0] |
      select(.name == "Recovery shelf" and (.spools | length) == 1 and
        .spools[0].starting_grams == 417 and .spools[0].remaining_grams == 417) |
      [.code, .spools[0].code] | select(map(length) == [3,5]) | join(":")') ||
      fail "$product: missing or changed inventory after $1"
    [ "$labels" = "${original_labels:-$labels}" ] || fail "$product: inventory labels changed"
    original_labels=$labels
  fi
}

expect_refusal() {
  # A timeout, a Compose error or another startup failure is not a pass.
  status=0
  output=$(compose run --rm -T --no-deps --entrypoint timeout \
    -e "FILAMENT_MODE=$1" -e PRISM3D_SESSION_KEY filament 45 filament-service 2>&1) || status=$?
  case "$status:$output" in
    1:*"$2"*) ;;
    *) fail "$product: expected Filament to refuse mode $1 ($2)" ;;
  esac
}

check_product() (
  product=$1
  project="prism3d-check-$product-$(openssl rand -hex 12)"
  session=$(openssl rand -base64 32)
  original_labels=''
  active=no
  tmp=$(mktemp -d)
  trap cleanup EXIT
  trap 'exit 1' INT TERM HUP
  cat >"$tmp/private.yaml" <<'YAML'
services:
  proxy:
    ports: !reset []
networks:
  default:
    internal: true
YAML
  if [ "$product" = workshop ]; then
    db=prism3d port=8080 other_mode=standalone
    baseline=crates/prism3d/migrations/0001_workshop.sql
    history=_sqlx_migrations version=1
  else
    db=filament port=8081 other_mode=bundled
    baseline=crates/filament-service/migrations/standalone/0000_filament_tables.sql
    history=_filament_migrations version=0
  fi

  echo "$project: checking isolation"
  preflight
  active=yes
  if [ "$build" = --no-build ]; then
    engine tag -- "$filament_image" "$project-filament"
    if [ "$product" = workshop ]; then
      engine tag -- "$workshop_image" "$project-prism3d"
    fi
  fi
  echo "$product: clean install"
  compose up "$build" -d --wait --wait-timeout 120
  verify fresh

  echo "$product: migrating inventory from $baseline"
  stop_apps
  seed_baseline
  compose up --no-build -d --wait --wait-timeout 120
  verify upgraded

  echo "$product: recreating containers with current images and retained volumes"
  compose up --no-build --force-recreate -d --wait --wait-timeout 120
  verify recreated

  echo "$product: backup and restore to a fresh database"
  stop_apps
  compose exec -T postgres pg_dump -U "$db" -Fc "$db" >"$tmp/stock.dump"
  empty_database before_restore
  compose exec -T postgres pg_restore -U "$db" -d "$db" --exit-on-error <"$tmp/stock.dump"
  compose up --no-build -d --wait --wait-timeout 120
  verify restored

  echo "$product: rejecting an invalid mode and the other product's migration history"
  stop_apps
  expect_refusal invalid "FILAMENT_MODE must be"
  expect_refusal "$other_mode" "database migration failed: migration"
)

check_product workshop
check_product standalone
echo "Workshop and standalone Filament recovery checks passed"

# Install Prism3D or Filament by Prism3D (alpha)

Pick **one product per installation**. The same `filament` image runs in
both. This guide builds from a checkout. For a tagged prerelease, use the
[public alpha packages](alpha.md) instead of building locally. Home Assistant App packaging is
separate from using Home Assistant sensors.

| Product | Compose | Helm | Sign-in owner |
|---|---|---|---|
| Prism3D workshop | `compose.yaml` | `deploy/charts/prism3d` | `prism3d` |
| Filament by Prism3D | `compose.filament.yaml` | `deploy/charts/filament` | `filament` |

Never layer the product files, share their databases, or switch modes
against an existing database. Use separate domains, keys, providers and
backups. Standalone starts only Filament, Caddy and a dedicated Postgres
database. It does not need printer tables, Projects, a bucket or search.
Invalid modes and incompatible migration histories stop startup.

## Start a local sandbox

Run from the repository root with Docker Compose 2.24.4 or later. Use
private shells. For a workshop:

```sh
export PRISM3D_SESSION_KEY="$(openssl rand -base64 32)"
docker compose -p workshop -f compose.yaml up --build -d --wait
docker compose -p workshop -f compose.yaml logs prism3d | grep 'Setup code'
```

Open `http://localhost:8080/login`. For a separate inventory use the
[standalone quick start](filament-standalone.md#disposable-compose-sandbox)
on `http://localhost:18080`. Use separate browser profiles on localhost;
ports do not separate cookies. The development workshop can generate an
ephemeral session key if omitted. Standalone always requires its own
`FILAMENT_STANDALONE_SESSION_KEY`. Preserve these base64 keys (at least
32 random bytes) across restarts. Keep credentials out of Git, terminal
history, shared logs and expanded `docker compose config` output.

The sandbox Postgres trusts its private `database` network. Don't publish
its port or join other containers to it. For a lasting deployment use an
empty, dedicated Postgres 17 database with a migration-capable owner, a
private connection and the appropriate overlay:

| Additional file (after the product file) | Required URL variable |
|---|---|
| `compose.external-db.yaml` | `PRISM3D_DATABASE_URL` |
| `compose.filament.external-db.yaml` | `FILAMENT_STANDALONE_DATABASE_URL` |

These omit the bundled database. Supply a `postgres://` URL from a secret
manager, percent-encoding the credentials. In the workshop all application
processes and `workshop-schema` use this URL. Keep the same `-p` and ordered `-f` arguments for
every operation, including logs and backups. Add profile overlays **after**
the database choice and local custom mounts last. For an existing project,
follow [Upgrade and restore](#upgrade-and-restore) before changing overlays.

## Ingress and identity

Only Caddy publishes a loopback port. On Kubernetes route the entire `/`
path of one HTTPS host through the cluster's TLS ingress to port 80 of the
chart's ClusterIP Service. Preserve the Host, cookies, redirects, uploads,
WebSockets and streaming responses. Do not route to private application
ports or expose Postgres. Limit ingress to trusted proxies; configure
trusted proxy addresses and the Spoolman allowlist separately.

Before creating accounts or labels, choose the final
[HTTPS origin](https-address.md), without a path. Set `PRISM3D_PUBLIC_URL`
for the workshop, `FILAMENT_STANDALONE_PUBLIC_URL` for standalone Compose
or `publicUrl` for either chart. This controls callback and QR destinations,
not TLS installation. Changing domains can invalidate passkeys and labels.

Use the newest private setup code to [make the first Admin](first-sign-in.md).
Enable **Require sign-in** before opening access outside a trusted network.
Until then Guests can monitor but not edit. Passkeys need no provider.
For [optional providers](sign-in-providers.md), mount `providers.toml` and
its referenced secret files on the sign-in owner only. In Compose set
`PRISM3D_PROVIDERS_FILE` or `FILAMENT_STANDALONE_PROVIDERS_FILE` to the
in-container path. In Helm set `providersSecret` to a Secret containing
the files, mounted at `/run/prism3d/providers` or `/run/filament/providers`.
Register `<publicUrl>/login/callback`. Do not expose setup codes in tickets.

An Admin can optionally connect Home Assistant in **Settings → General**.
[Sensor linking and drying](filament-standalone.md#optional-home-assistant-readings)
do not supply login, and inventory does not require Home Assistant.

## Install with Helm

Use only an authorized cluster. Build the `prism3d`, `filament` and
`projects` Dockerfile targets from the same revision, or only `filament`
for standalone. Make them available to the nodes under immutable tags or
digests. Replace the example image names below. The workshop requires
Kubernetes 1.33+. The `workshop-schema` init container runs `prism3d migrate`
using the same Prism3D image as the server. It must exit successfully before
the regular containers start; Filament does not wait for server readiness.
There is one StatefulSet
ordinal and one printer connection owner. Never scale it, force-delete a
pod on a partitioned node, or point two releases at the same workshop.
Standalone uses one Recreate Deployment. Only the proxy listens outside
pod loopback. Keep untrusted sidecars out of these pods.

In a dedicated namespace provision these Secrets outside Helm:

- `auth`: `DATABASE_URL` and `PRISM3D_SESSION_KEY`. No other container
  receives the session key. Never pass credentials in Helm values.
- `settings`: a file `key` with 64 random hexadecimal digits, unique to
  the installation. Required for the workshop. For standalone it is
  [optional for local models](filament-standalone.md#optional-settings-key-for-ai-providers).
- `storage-key` for Projects: another independent 64-hex-digit `key` to
  encrypt storage settings. `projects.storageSecret` can name a separate
  Secret with `PROJECT_S3_ENDPOINT`, `PROJECT_S3_BUCKET`, `PROJECT_S3_REGION`,
  `PROJECT_S3_ACCESS_KEY_ID` and `PROJECT_S3_SECRET_ACCESS_KEY` for a private,
  pre-existing S3-compatible bucket. Compose accepts the same variables.

Use managed Postgres or install the optional **single-instance**, non-HA
`deploy/charts/postgres` chart with a default storage class. Install one release
per product. Its `db` Secret needs separate `POSTGRES_PASSWORD` (bootstrap)
and `APP_PASSWORD` values. The following example assumes a `workshop`
namespace and an application URL of
`postgres://prism3d:<encoded-app-password>@db-local/prism3d`. For standalone
use the `inventory` namespace, `database=filament`, and user and database
`filament`. Initialization runs only on an empty claim. Rotating the Secret
alone does not rotate a database password.

```sh
helm install local deploy/charts/postgres -n workshop --wait \
  --set database=prism3d,existingSecret=db,size=8Gi
helm install workshop deploy/charts/prism3d -n workshop --wait \
  --set image=prism3d:alpha,filamentImage=filament:alpha,projects.image=projects:alpha \
  --set publicUrl=https://workshop.example.org,existingSecret=auth,settingsKeySecret=settings \
  --set projects.settingsKeySecret=storage-key,projects.storageSecret=bucket
```

For **standalone** with its own prepared database:

```sh
helm install inventory deploy/charts/filament -n inventory --wait \
  --set image=filament:alpha,publicUrl=https://filament.example.org,existingSecret=auth
kubectl -n inventory logs deployment/filament-inventory -c filament | grep 'Setup code'
```

The Services in these examples are `prism3d-workshop` and
`filament-inventory`. Supply your own DNS, certificate, ingress and network
policy. No chart provisions an external bucket or a public endpoint.

## Workshop profiles and health

| Choice | Compose overlay | Workshop Helm values |
|---|---|---|
| Without Projects or workflow | `compose.no-projects.yaml` | `projects.enabled=false,workflow=false` |
| Keep Projects, omit queue access and staging | `compose.no-workflow.yaml` | `workflow=false` |
| Without local search | `compose.no-searxng.yaml` | Already omitted |
| Service health export | `compose.telemetry.yaml` plus `PRISM3D_OTLP_HOST` | `otlpHost` |

The full Compose sandbox includes private RustFS storage and SearXNG;
Helm uses operator-supplied object storage and no local search engine.
`projects.connectorsSecret` supplies optional `PROJECT_DISCOVER_KEY`,
`PROJECT_COMMUNITY_KEY` and MyMiniFactory client credentials. See
[Discover](discover.md) and [Library](projects-library.md). The reduced
profile removes Projects services, not the alpha shell's existing links;
an authenticated request for an omitted app returns 404. A service outage
is different. The queue is still compiled into `prism3d`. There are no
independent slicer or CAD processes to enable today; see
[ADR 0010](../adr/0010-running-services.md#the-services).

In workshop Compose, `workshop-schema` waits for the bundled Postgres health
check when present, applies the existing workshop migrations, and exits.
Prism3D and bundled Filament both wait for that successful exit, not for
each other's health. Projects and standalone Filament still run their own
migrations. The migration command needs only `DATABASE_URL` and does not
start any listeners or connect to printers. If it fails, inspect
`docker compose ... logs workshop-schema` or
`kubectl -n workshop logs prism3d-workshop-0 -c workshop-schema` privately.
If you override `DATABASE_URL` in custom Compose files, make sure the
migration and application containers receive the same URL.

Probe `/health` on the workshop proxy and `/api/filament/health` on
standalone. Private checks run against each application's own listener.
Compose still waits for healthy Prism3D before starting Caddy.
The workshop Service publishes its sole Caddy endpoint even when the pod
is unready. This keeps sign-in and Printers available during a Filament or
Projects outage. Use `/health`, not endpoint presence, to check the proxy
and host. A failed app probe still blocks `helm --wait`.

Compose checks Postgres with `pg_isready` over TCP. The Postgres chart
connects over TCP with `APP_PASSWORD` as the application role and checks
database ownership and permission to create in `public`. If first startup
was interrupted, preserve the claim, check the Secret and private logs,
and initialize a fresh claim under a new release name. Restore any data
before switching the application URL. Restarting with a nonempty data
directory does not rerun initialization. Probes do not check printer
connectivity or the contents of a backup.

Telemetry is off by default. Supply only `host[:port]` (for example
`collector.example.org:4318`); the collector sends status and duration of
synthetic proxy, printer service and Filament checks over HTTPS to
`/v1/metrics` every 30 seconds. It does not feed the UI. Use the standard
Compose proxy network, not the Tailscale network-mode overlay, with
telemetry. Neither the collector nor its destination is a sign-in service.

## Upgrade and restore

1. Record the current revision, image digests, profile files and origin.
   Stop writes, including background workers, before backup. Keep Postgres
   running. On Compose stop `proxy`, `filament`, and, if installed, `prism3d`
   and `projects`. For Helm take the application workload offline, not the
   database StatefulSet. Confirm the old connection owner has stopped.
2. Take an encrypted backup of the database, matching settings and identity
   keys, provider files and any project objects and filesystem roots.
   For Compose preserve `prism3d_settings`, `project_storage_keys`,
   `project_storage_settings_keys` and `projects_blobs` when present.
   Standalone has its own optional settings-key file. Never use key
   replacement as a restore strategy. Never share dumps; they include
   private records and credentials.
3. **Before the first upgrade from an anonymous Postgres volume**, dump
   the old database using the old Compose files. Both sandboxes now mount
   a project-scoped `postgres_data` volume. A new named volume does not
   adopt the old data automatically. If keeping bundled Postgres, start
   only `postgres` with the new files and restore the dump into the empty
   database before starting apps.
   Retain the old volume until you verify recovery. Do not run `down -v`
   on retained installations. Helm's `data-db-local-0` claim survives
   uninstall; do not reuse it for another product.
4. For ordinary upgrades keep the volumes, update the images together and
   run `docker compose ... up --build -d --wait` or `helm upgrade` with
   the complete saved configuration and `--wait`. The workshop schema is
   migrated before Prism3D and bundled Filament start. If initialization
   fails, keep traffic off, inspect private
   logs, and correct configuration or recover forward. Do not edit SQLx
   history or assume rolling back an image rolls back the database.
5. **When changing Compose profiles or database overlays**, keep the same
   dedicated project name. After backup, run `docker compose ... stop`
   using the old files. For an external database cutover,
   restore the dump to the new empty database before starting applications.
   Review `docker compose ... config --services` with the complete **new**
   file list. Use `docker compose ... up --build -d --wait --remove-orphans`
   with that list to remove omitted containers, not their named volumes.
   Verify `docker compose ... ps --all --orphans --services` against the
   new list before reopening traffic. Expect no `postgres` after switching
   to external Postgres, and no `projects`, `project-storage-init`, `rustfs`
   or `searxng` with `compose.no-projects.yaml`. Keep the old volumes and
   backups until recovery is verified.
6. To recover, restore into a **fresh** dedicated database, restore the
   matching files and keys, and start compatible images with the original
   origin. For Helm use a new `existingSecret` pointing at the restored
   database so the pod is recreated. Before enabling traffic, check health,
   sign-in, a known place and spool, their labels, permissions and a Projects
   file if applicable. Never start a second printer owner for verification.

Run from the checkout with `BACKUP_DIR` set to a protected backup directory.
For the workshop sandbox stopped except for Postgres:

```sh
umask 077
docker compose -p workshop -f compose.yaml exec -T postgres \
  pg_dump -U prism3d -Fc prism3d > "$BACKUP_DIR/workshop.dump"
# On the fresh destination, with Postgres running and no application writers:
docker compose -p workshop -f compose.yaml exec -T postgres \
  pg_restore -U prism3d -d prism3d --exit-on-error < "$BACKUP_DIR/workshop.dump"
```

For the standalone sandbox, keep `FILAMENT_STANDALONE_SESSION_KEY` set.
Replace `prism3d-filament` if you chose a different project name:

```sh
umask 077
docker compose -p prism3d-filament -f compose.filament.yaml exec -T postgres \
  pg_dump -U filament -Fc filament > "$BACKUP_DIR/filament.dump"
# On the fresh destination, with Postgres running and no application writers:
docker compose -p prism3d-filament -f compose.filament.yaml exec -T postgres \
  pg_restore -U filament -d filament --exit-on-error < "$BACKUP_DIR/filament.dump"
```

### Physical label acceptance

Use a reachable HTTPS alpha build with sign-in required. Print a spool and
a place label. With a signed-out browser, scan each using the native iPhone
camera and then the native Android camera. Confirm the expected hostname,
successful sign-in and return to the exact spool or place. Record each
device/OS, build, date and result separately on [#16](https://github.com/burdick-dev/prism3d/issues/16).
Do not post credentials or private addresses. A localhost browser test or
emulated phone is not a physical camera result.

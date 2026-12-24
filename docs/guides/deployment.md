# Install Prism3D or Filament by Prism3D (alpha)

Pick **one product per installation**. The workshop runs Filament inside
`prism3d`; standalone has its own `filament` image. This guide builds from a
checkout. For a tagged prerelease, use the
[public alpha packages](alpha.md) instead of building locally. Home Assistant App packaging is
separate from using Home Assistant sensors.

| Product | Compose | Helm | Sign-in owner |
|---|---|---|---|
| Prism3D workshop | `compose.yaml` | `deploy/charts/prism3d` | `prism3d` |
| Filament by Prism3D | `compose.filament.yaml` | `deploy/charts/filament` | `filament` |

These packages require a **fresh install**. Never layer the product files or
share databases across owners or installations. Use separate domains, keys,
providers and backups. Standalone runs Filament with its own Host and inventory
databases. It does not need Machines, Projects, a bucket or search. Filament uses
the same schema in each package; that does not make switching product modes an
installation migration.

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

Provision one database per **installed data owner**. The Compose sandbox
provisions these automatically with separate roles, volumes and private networks.
Don't publish database ports or connect other containers to those networks.

| Product | Owner | Compose service / volume | Database and role | Application environment |
|---|---|---|---|---|
| Workshop | Host | `postgres` / `postgres_data` | `prism3d` | `DATABASE_URL` |
| Workshop | Machines | `machines-postgres` / `machines_data` | `machines` | `PRISM3D_MACHINES_DATABASE_URL` |
| Workshop | Filament | `filament-postgres` / `filament_data` | `filament` | `PRISM3D_FILAMENT_DATABASE_URL` |
| Workshop, with Projects | Projects | `projects-postgres` / `projects_data` | `projects` | `DATABASE_URL` on the Projects service only |
| Workshop, with the workflow | Production | `production-postgres` / `production_data` | `production` | `PRISM3D_PRODUCTION_DATABASE_URL` |
| Standalone | Host | `host-postgres` / `host_data` | `prism3d` | `DATABASE_URL` |
| Standalone | Filament | `postgres` / `postgres_data` | `filament` | `PRISM3D_FILAMENT_DATABASE_URL` |

The current Compose and Helm packages still provide explicit PostgreSQL settings.
For a fresh Workshop process configured outside those packages, omitting
`PRISM3D_MACHINES_DATABASE_URL` selects SQLite for Printers. Set
`PRISM3D_MACHINES_SQLITE_PATH` to a private file on local persistent storage;
it defaults to `machines.sqlite3` in the process working directory. A configured
PostgreSQL URL must connect to a dedicated Machines database. An empty, invalid
or unreachable opt-in fails instead of opening a local file. This setting does
not change the database for any other owner, move media or readings, or
convert an existing installation.

An installed Filament owner run without its PostgreSQL URL uses a local SQLite
file instead. `PRISM3D_FILAMENT_SQLITE_PATH` selects that file; put it on
persistent storage local to the one process that owns it. This does not
convert existing data or run Host sign-in without PostgreSQL. See the
[Filament database settings](../../apps/filament/service/migrations/README.md).

The Projects service defaults to `projects.sqlite3` in `PROJECT_STORAGE_DATA_DIR`
when no `DATABASE_URL` is supplied to that process. This is the Projects owner
database, not the separate managed Storage `catalog.sqlite3` in the same private
volume. Keep both on local persistent storage and run only one Projects process
against the files. Set `DATABASE_URL` on Projects to opt into a dedicated
PostgreSQL database; an invalid setting fails startup. Existing Workshop
Compose and Helm settings still explicitly select PostgreSQL for Projects.
This is a fresh database choice, not a data conversion or a PostgreSQL-free
Workshop configuration.

For a lasting deployment, provision private Postgres 17 databases with
migration-capable owners and use the appropriate overlay:

| Additional file (after the product file) | Required variables |
|---|---|
| `deploy/compose/external-db.yaml` | `PRISM3D_DATABASE_URL` (Host), `PRISM3D_MACHINES_DATABASE_URL`, `PRISM3D_FILAMENT_DATABASE_URL`; `PRISM3D_PROJECTS_DATABASE_URL` when Projects is installed; `PRISM3D_PRODUCTION_DATABASE_URL` and `PRISM3D_HOST_GRANT_HISTORY` when the workflow is enabled |
| `deploy/compose/filament.external-db.yaml` | `FILAMENT_STANDALONE_HOST_DATABASE_URL` (Host), `PRISM3D_FILAMENT_DATABASE_URL` |

These omit the bundled databases. Supply `postgres://` URLs from a secret
manager, percent-encoding the credentials. URLs must address different
databases, even when the databases are on the same Postgres server; use a
separate role for each. Only `prism3d` and `workshop-schema` receive the
workshop's Host, Machines, Filament and enabled Production URLs. The Host grant history is a non-secret,
installation-specific UUID. Keep it across ordinary restarts; use a new
UUID after a divergent Host restore. The default Compose UUID is for the
disposable sandbox. Keep the same `-p` and ordered
`-f` arguments for every operation, including logs and backups. Always list the
product file first: Compose resolves every file's relative paths from its folder. Add profile overlays **after**
the database choice and local custom mounts last. See
[recovery](#upgrade-and-restore) before changing an existing installation.

## Ingress and identity

Only Caddy publishes a loopback port. On Kubernetes route the entire `/`
path of one HTTPS host through the cluster's TLS ingress to port 80 of the
chart's ClusterIP Service. Preserve the Host, cookies, redirects, uploads,
WebSockets and streaming responses. Do not route to private application
ports or expose Postgres. Limit ingress to trusted proxies; configure
trusted proxy addresses and the Spoolman allowlist separately.

Inside the workshop, Caddy sends Filament routes to Prism3D's private Unix
socket at `/run/prism3d/ingress/workshop.sock`. Host handles human sessions
in the same process. Prism3D accepts Caddy's client-address headers only
on that socket, not over TCP. Do not mount the ingress directory in other
containers or expose another way to reach the socket. Projects still uses
Caddy's forward-auth check and its own upstream.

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

Use only an authorized cluster. Build `prism3d` and, if used, `projects`
from the same revision, or only `filament` for standalone. The `prism3d`
and `filament` images both carry the Filament web assets and the pinned
catalog, which each binary validates during the build. Make the images
available to the nodes under immutable tags or digests. Replace the example
image names below. The workshop requires
Kubernetes 1.33+. The `workshop-schema` init container runs `prism3d migrate`
against the configured databases using the same Prism3D image as the server. It must
exit successfully before the regular containers start. Remove any old
`filamentImage` Helm value; the workshop chart no longer accepts it.
There is one StatefulSet
ordinal and one printer connection owner. Never scale it, force-delete a
pod on a partitioned node, or point two releases at the same workshop.
Standalone uses one Recreate Deployment. Only the proxy listens outside
pod loopback. Keep untrusted sidecars out of these pods.

In a dedicated namespace provision these Secrets outside Helm:

- `auth`: `DATABASE_URL` (Host), `PRISM3D_FILAMENT_DATABASE_URL` and
  `PRISM3D_SESSION_KEY` for either product. The workshop also requires
  `PRISM3D_MACHINES_DATABASE_URL` and, when the Projects sidecar is enabled,
  `PRISM3D_PROJECTS_DATABASE_URL`. When
  the workflow is enabled, also set `PRISM3D_PRODUCTION_DATABASE_URL` and
  `PRISM3D_HOST_GRANT_HISTORY`. Only Projects reads its database key, and
  only the Host reads the session key.
  Never pass credentials in Helm values.
- `settings`: a file `key` with 64 random hexadecimal digits, unique to
  the installation. Required for the workshop. For standalone it is
  [optional for local models](filament-standalone.md#optional-settings-key-for-ai-providers).
- Optional `projects.storageS3Secret`: a separate Secret with `key` and
  `slots.json` for [deployment-approved S3 buckets](projects-library.md#connect-a-trusted-s3-compatible-bucket).
  The default local Library needs no extra Secret.

Projects gets one `ReadWriteOnce` claim for its private SQLite Storage
catalog and default Library, separate from its dedicated PostgreSQL database.
The default request is `projects.storageSize=10Gi`. Use a storage class with
local disk semantics for SQLite (set `projects.storageClassName` when needed).
This is single-instance storage, not a shared filesystem for replicas.

Use managed Postgres or install the optional **single-instance**, non-HA
`deploy/charts/postgres` chart with a default storage class. Install a release
per installed owner. Each database release needs its own Secret with
`POSTGRES_PASSWORD` (bootstrap) and `APP_PASSWORD`. Build the Secret URL as
`postgres://<database>:<encoded-app-password>@db-<release>/<database>` using
the service and database names below. For standalone use the `inventory`
namespace and provision Host (`database=prism3d`) and Filament
(`database=filament`) with their own Secrets. Initialization runs only on an
empty claim. Rotating the Secret alone does not rotate a database password.

```sh
helm install local deploy/charts/postgres -n workshop --wait \
  --set database=prism3d,existingSecret=db,size=8Gi
helm install machines deploy/charts/postgres -n workshop --wait \
  --set database=machines,existingSecret=machines-db,size=8Gi
helm install stock deploy/charts/postgres -n workshop --wait \
  --set database=filament,existingSecret=stock-db,size=8Gi
helm install library deploy/charts/postgres -n workshop --wait \
  --set database=projects,existingSecret=library-db,size=8Gi
helm install queue deploy/charts/postgres -n workshop --wait \
  --set database=production,existingSecret=queue-db,size=8Gi
helm install workshop deploy/charts/prism3d -n workshop --wait \
  --set image=prism3d:alpha,projects.image=projects:alpha \
  --set publicUrl=https://workshop.example.org,existingSecret=auth,settingsKeySecret=settings
```

For **standalone** with its own prepared Host and Filament databases:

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
| Without Projects or workflow | `deploy/compose/no-projects.yaml` | `projects.enabled=false,workflow=false` |
| Keep Projects, omit the queue, its database and staging | `deploy/compose/no-workflow.yaml` | `workflow=false` |
| Without local search | `deploy/compose/no-searxng.yaml` | Already omitted |
| Allow deployment-approved S3 destinations | `deploy/compose/project-s3.yaml` | `projects.storageS3Secret` |
| Service health export | `deploy/compose/telemetry.yaml` plus `PRISM3D_OTLP_HOST` | `otlpHost` |

Both packages default to a persistent local Library with no object server.
Compose includes SearXNG; Helm does not ship a local search engine.
`projects.connectorsSecret` supplies optional `PROJECT_DISCOVER_KEY`,
`PROJECT_COMMUNITY_KEY` and MyMiniFactory client credentials. See
[Discover](discover.md) and [Library](projects-library.md). The reduced
profile removes Projects services, not the alpha shell's existing links;
an authenticated request for an omitted app returns 404. A service outage
is different. The [read-only queue](../development/production-queue.md) runs inside
`prism3d`, not in a Production process. There are no
independent slicer or CAD processes to enable today; see
[ADR 0010](../adr/0010-running-services.md#the-services).

In workshop Compose, `workshop-schema` waits for the Host, Machines, Filament
and enabled Production databases when local. The job runs the same owner
migrations as normal Prism3D startup, with no session key, HTTP listener or
printer connection. Prism3D waits for the job; Projects has its own startup
and does not wait for the job or share its database. Standalone Filament
runs the Host and Filament migrations before listening.
If it fails, inspect
`docker compose ... logs workshop-schema` or
`kubectl -n workshop logs prism3d-workshop-0 -c workshop-schema` privately.
If you override the database URLs in custom Compose files, make sure the
migration and application containers receive matching URLs.

Probe `/health` for the workshop and `/api/filament/health` for Filament
(mounted or standalone). Private readiness probes check both paths on
the workshop's TCP listener. This health path does not grant trust to
client-address headers on TCP.
Compose still waits for healthy Prism3D before starting Caddy.
The workshop Service publishes its sole Caddy endpoint even when the pod
is unready. This keeps sign-in, Printers and mounted Filament available
if just Projects is down. An unavailable Prism3D process affects both
Printers and Filament. Use `/health`, not endpoint presence, to check the
proxy and host. A failed app probe still blocks `helm --wait`.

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

There is no upgrade or data import from a previous pre-Milestone 1 schema,
including previous packages that already put some owners in separate databases.
Keep the old release, databases, keys and files intact. Evaluate this release
under a new Compose project or Helm release with fresh databases and separate
Library storage. Don't reuse old volumes or claims, edit SQLx histories or
restore an old shared dump into an owner database.

For recovery of a compatible owner-database installation:

1. Record the release revision and image digests, origin, profile selection and
   owner-to-database mapping. Stop application writes and background workers, not
   Postgres. Confirm the old printer connection owner is stopped.
2. Export a separate encrypted backup for **each installed owner** in the
   Compose table above (or its external/Helm equivalent). Keep the matching
   settings encryption key, session key and provider files outside the dumps.
   Preserve `prism3d_settings` or the standalone settings-key file if used.
   When Projects is installed, preserve `projects_storage` in Compose or the
   `project-storage` claim in Helm, plus any other enrolled filesystem roots,
   S3 buckets, and matching trusted S3 configuration and key. Preserve the
   Storage catalog and the exact destinations together with the Projects
   PostgreSQL dump: that dump does not contain the Library bytes or catalog.
   If the workflow is enabled, preserve the Host
   grant history with its configuration and back up Production separately.
3. Start only the destination databases and restore each selected dump into its
   matching empty database. Use compatible images, the original origin and keys,
   and the saved release selection. In Helm use a new `existingSecret` naming
   the selected destination URLs (leave unselected owners' URLs unchanged). On
   Compose review `config --services` with the complete file list before
   starting the application. Don't run `down -v` on retained installs or reuse
   another installation's database claim.
4. Before reopening traffic, check health, sign-in, permissions, a known spool
   and label, and a Projects file if installed. Restoring one owner does not roll
   back its peers; reconcile references to records outside that restore point.
   Rotate the Host grant history after a divergent **Host** restore. Never start
   a second printer owner or replay equipment commands to verify recovery.

For example, export Workshop Machines into a protected `BACKUP_DIR` while
application services are stopped. Repeat for the installed owners, replacing
the service, role and database with the matching row in the table. For
standalone use `compose.filament.yaml` with the standalone session key set.

```sh
umask 077
docker compose -p workshop -f compose.yaml exec -T machines-postgres \
  pg_dump -U machines -Fc machines > "$BACKUP_DIR/machines.dump"
# On the fresh destination project with only the selected Postgres running:
docker compose -p workshop-recovery -f compose.yaml exec -T machines-postgres \
  pg_restore -U machines -d machines --exit-on-error < "$BACKUP_DIR/machines.dump"
```

These are recovery inputs for [#622](https://github.com/burdick-dev/prism3d/issues/622)
and [#544](https://github.com/burdick-dev/prism3d/issues/544), not an online
snapshot service. Independently timed dumps taken during writes do not establish
a consistent point across owners and file storage.

### Physical label acceptance

Use a reachable HTTPS alpha build with sign-in required. Print a spool and
a place label. With a signed-out browser, scan each using the native iPhone
camera and then the native Android camera. Confirm the expected hostname,
successful sign-in and return to the exact spool or place. Record each
device/OS, build, date and result separately on [#16](https://github.com/burdick-dev/prism3d/issues/16).
Do not post credentials or private addresses. A localhost browser test or
emulated phone is not a physical camera result.

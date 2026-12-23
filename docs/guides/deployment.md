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

The workshop sandbox starts `postgres` for Host and Printers, and
`filament-postgres` for Filament. It also starts `projects-postgres` when Projects
is installed and `production-postgres` when the Production queue is enabled. Each trusts
only a separate, private Compose network. Don't publish their ports or join
other containers to those networks. For a lasting deployment use dedicated
Postgres 17 databases with migration-capable owners, private connections and
the appropriate overlay:

| Additional file (after the product file) | Required URL variables |
|---|---|
| `deploy/compose/external-db.yaml` | `PRISM3D_DATABASE_URL`, `PRISM3D_FILAMENT_DATABASE_URL`; `PRISM3D_PROJECTS_DATABASE_URL` when Projects is installed; `PRISM3D_PRODUCTION_DATABASE_URL` and `PRISM3D_HOST_GRANT_HISTORY` when the workflow is enabled |
| `deploy/compose/filament.external-db.yaml` | `FILAMENT_STANDALONE_DATABASE_URL` |

These omit the bundled databases. Supply `postgres://` URLs from a secret
manager, percent-encoding the credentials. The workshop's URLs must point
to different databases; use a separate role for each. Only `prism3d` and
`workshop-schema` receive the Filament and Production URLs. Only `projects`
receives the Projects URL, as its `DATABASE_URL`. An installed module with
a missing URL refuses startup. The Host grant history is a non-secret,
installation-specific UUID. Keep it across ordinary restarts; use a new
UUID after a divergent Host restore. The default Compose UUID is for the
disposable sandbox. Keep the same `-p` and ordered
`-f` arguments for every operation, including logs and backups. Always list the
product file first: Compose resolves every file's relative paths from its folder. Add profile overlays **after**
the database choice and local custom mounts last. For an existing project,
follow [Upgrade and restore](#upgrade-and-restore) before changing overlays.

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

- `auth`: `DATABASE_URL` and `PRISM3D_SESSION_KEY`, plus
  `PRISM3D_FILAMENT_DATABASE_URL` for the workshop and
  `PRISM3D_PROJECTS_DATABASE_URL` when the Projects sidecar is enabled. When
  the workflow is enabled, also set `PRISM3D_PRODUCTION_DATABASE_URL` and
  `PRISM3D_HOST_GRANT_HISTORY`. Only Projects reads its database key, and
  only the Host reads the session key.
  Never pass credentials in Helm values.
- `settings`: a file `key` with 64 random hexadecimal digits, unique to
  the installation. Required for the workshop. For standalone it is
  [optional for local models](filament-standalone.md#optional-settings-key-for-ai-providers).
- Optional `projects.storageS3Secret`: a separate Secret with `key` and
  `slots.json` for [deployment-approved S3 buckets](projects-library.md#connect-a-trusted-s3-compatible-bucket).
  No additional Secret is needed for the default local Library.

Projects gets one `ReadWriteOnce` claim for its private Storage catalog and
default Library, separate from its PostgreSQL data. The default request is
`projects.storageSize=10Gi`. Use a storage class with local disk semantics for
SQLite (set `projects.storageClassName` when the cluster's default is not
suitable). This is single-instance storage, not a shared filesystem for replicas.

Use managed Postgres or install the optional **single-instance**, non-HA
`deploy/charts/postgres` chart with a default storage class. Install a release
per configured database: four for a full workshop, or one for standalone
Filament. Each database release needs
its own Secret with `POSTGRES_PASSWORD` (bootstrap) and `APP_PASSWORD`.
In the `workshop` example below, use
`postgres://prism3d:<encoded-app-password>@db-local/prism3d` for `DATABASE_URL`
`postgres://filament:<encoded-app-password>@db-stock/filament` for
`PRISM3D_FILAMENT_DATABASE_URL`,
`postgres://projects:<encoded-app-password>@db-library/projects` for
`PRISM3D_PROJECTS_DATABASE_URL`, and
`postgres://production:<encoded-app-password>@db-queue/production` for
`PRISM3D_PRODUCTION_DATABASE_URL`. For standalone Filament use the `inventory`
namespace and only one release with `database=filament`. Initialization runs
only on an empty claim. Rotating the Secret alone does not rotate a database
password.

```sh
helm install local deploy/charts/postgres -n workshop --wait \
  --set database=prism3d,existingSecret=db,size=8Gi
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

In workshop Compose, `workshop-schema` waits for the Workshop, Filament and
enabled Production Postgres health checks when local. It checks the Workshop
for legacy shared data before applying its migrations, and checks for a
nonempty legacy queue before initializing Production. Prism3D and bundled Projects wait for
that successful exit; it never connects to Projects Postgres. Projects
and standalone Filament run their own migrations before listening.
The migration command receives the Workshop, Filament and enabled Production URLs
but no session key, and does not start listeners or connect to printers.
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

The old workshop package used one shared database with a Filament sidecar.
There is no in-place upgrade from that pre-Milestone 1 layout. Keep the
original database or volume, its backup, and the matching deployment files
and images. Do not reset that workshop, point both URLs at its database, or
restore its shared dump into either new owner store. Use a different Compose
project or Helm release with fresh databases to evaluate this release.

With the **same** Compose project, the new files still point the Workshop
at `postgres_data`. Compose can create the new empty `filament_data` volume
and start PostgreSQL, but `workshop-schema` checks the Workshop history
first. It rejects legacy history before initializing Filament's schema,
changing inventory, or opening a listener. With Helm, the current chart
requires the selected database URLs in the auth Secret. Its
`workshop-schema` job checks them in the same order; a refused job must not
be worked around by replacing the stored database or rerunning migrations
with blank history.

The same rule applies to a workshop that already split Filament but still
stored Projects in the Workshop database. If Projects tables or migration
history are present, `workshop-schema` refuses **before applying migrations**;
the server refuses if started directly too. Compose may create an empty
`projects_data` volume, but the Projects service cannot pass the startup gate.
Helm's init container prevents the application containers from starting.
Disabling Projects does not turn a mixed Workshop database into a supported
store. Keep the old database, Library storage, keys and matching release
intact. To retain access, keep using that compatible release. Do not remove
tables or history, bypass the schema job, or point the new Library at the
old bucket or managed roots with an empty database. There is no supported
conversion from the shared layout. The first managed Storage version is also
fresh-only for Projects installations already using a dedicated PostgreSQL
database with legacy files. Keep the existing installation intact. For a new
evaluation use separate fresh databases **and** separate Library storage.

The Production queue check refuses to replace a nonempty legacy queue with a
new store. Preserve the original database and release. Do not delete queue
records to get past the check; this release does not migrate them.

1. Record the current revision, image digests, profile files and origin.
   Stop writes, including background workers, before backup. Keep Postgres
   running. On Compose stop `proxy` and either `filament` (standalone) or
   `prism3d` and, if installed, `projects` (workshop). For Helm take the
   application workload offline, not the database StatefulSets. Confirm
   the old connection owner has stopped.
2. Take an encrypted backup of each database, matching settings and identity
   keys, provider files and any project objects and filesystem roots.
   For Compose preserve `prism3d_settings` and `projects_storage` when present.
   For Helm preserve the Projects `project-storage` claim; it contains both the
   SQLite catalog and the default Library. Keep any trusted S3 configuration and
   key as well. For legacy releases preserve their original bucket, keys and
   volumes unchanged; this release does not enroll them. Back up
   the workflow's `production_data` separately from `postgres_data` and
   `filament_data`. Record the Host grant history with the deployment settings.
   Standalone has its own optional settings-key file. Never use key
   replacement as a restore strategy. Never share dumps; they include
   private records and credentials.
3. **Before the first upgrade from an anonymous Postgres volume**, dump
   the old database using the old Compose files. Both sandboxes now mount
   a project-scoped `postgres_data` volume; the workshop has a separate
   `filament_data` volume and, when installed, `projects_data`. A new named
   volume does not adopt the old data automatically. For a compatible dump,
   start only the matching database container and restore it before starting
   any application.
   Retain the old volume until you verify recovery. Do not run `down -v`
   on retained installations. Helm's `data-db-local-0` claim survives
   uninstall; do not reuse it for another product.
4. For ordinary upgrades keep the volumes, update the images together and
   run `docker compose ... up --build -d --wait` or `helm upgrade` with
   the complete saved configuration and `--wait`. The selected schemas are
   migrated before Prism3D starts. If initialization
   fails, keep traffic off, inspect private
   logs, and correct configuration or recover forward. Do not edit SQLx
   history or assume rolling back an image rolls back the database.
5. **When changing Compose profiles or database overlays**, keep the same
   dedicated project name. After backup, run `docker compose ... stop`
   using the old files. For an external database cutover,
   restore each dump to its matching new empty database before starting applications.
   Review `docker compose ... config --services` with the complete **new**
   file list. Use `docker compose ... up --build -d --wait --remove-orphans`
   with that list to remove omitted containers, not their named volumes.
   Verify `docker compose ... ps --all --orphans --services` against the
   new list before reopening traffic. Expect no `postgres`, `filament-postgres`,
   `projects-postgres` or `production-postgres` after switching to external Postgres.
   Without the workflow, `production-postgres` is omitted without losing Projects.
   Expect no `projects`, `projects-postgres` or `searxng` with
   `deploy/compose/no-projects.yaml`. Keep the old volumes and
   backups until recovery is verified.
6. To recover, restore into **fresh** dedicated databases, restore the
   matching files and keys, and start compatible images with the original
   origin. For Helm use a new `existingSecret` pointing at the restored
   databases so the pod is recreated. Before enabling traffic, check health,
   sign-in, a known place and spool, their labels, permissions and a Projects
   file if applicable. Never start a second printer owner for verification.

Run from the checkout with `BACKUP_DIR` set to a protected backup directory.
For the workshop sandbox stopped except for Postgres:

```sh
umask 077
docker compose -p workshop -f compose.yaml exec -T postgres \
  pg_dump -U prism3d -Fc prism3d > "$BACKUP_DIR/workshop.dump"
docker compose -p workshop -f compose.yaml exec -T filament-postgres \
  pg_dump -U filament -Fc filament > "$BACKUP_DIR/workshop-filament.dump"
docker compose -p workshop -f compose.yaml exec -T projects-postgres \
  pg_dump -U projects -Fc projects > "$BACKUP_DIR/workshop-projects.dump"
# On the fresh destination, with Postgres running and no application writers:
docker compose -p workshop -f compose.yaml exec -T postgres \
  pg_restore -U prism3d -d prism3d --exit-on-error < "$BACKUP_DIR/workshop.dump"
docker compose -p workshop -f compose.yaml exec -T filament-postgres \
  pg_restore -U filament -d filament --exit-on-error < "$BACKUP_DIR/workshop-filament.dump"
docker compose -p workshop -f compose.yaml exec -T projects-postgres \
  pg_restore -U projects -d projects --exit-on-error < "$BACKUP_DIR/workshop-projects.dump"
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

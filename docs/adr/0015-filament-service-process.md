# Share one Filament module between standalone and bundled releases

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-11

## Context and Problem Statement

Today `filament-service` runs as a separate program. How can the same inventory code run in both [release compositions](0010-running-services.md) without depending on Machines or implementing a second sign-in?

## Decision Drivers

- One writer for each table (ADR 0010).
- A shipped migration is never edited, and each data-owning app has a database of its own (ADR 0007).
- One origin, and no second sign-in (ADR 0004, ADR 0008).
- The Spoolman-compatible API uses no sign-in, and trusts only the client address the ingress reports (ADR 0014).
- Compose, Helm and Home Assistant use the same modules for a release (ADR 0006).
- The `filament` library holds no HTTP or storage code.

## Considered Options

- A Filament module with its own database and a host-verified caller
- A separate Filament process behind the proxy
- Filament reading session cookies and identity tables itself

## Decision Outcome

Register the **same Filament module** with the host in both releases. It receives a verified caller and checks permissions on the resource. Its storage, migrations and operations belong to Filament even though it shares a process with the host.

**The module:**
- `filament-service` is an independently testable library in the target layout. It owns the filament HTTP API, the Spoolman-compatible API, and the storage of places, spools, tags and drying entries.
- The `filament` crate stays a library of spool rules with no HTTP or storage. It is shared code: the filament service and the printer service may both use it.
- Filament exposes its operations through published contracts. In both releases it reads climate and dryer measurements through [Observations](0013-sampled-readings.md). Only the bundle subscribes to Machines for job usage and slot occupancy.

**Its database and migrations:**

- Filament has a database of its own, SQLite by default and Postgres by opt-in ([ADR 0001](0001-runtime-baseline.md)), bundled or standalone. No other app's tables are in it, and it reads no other app's database.
- It has one migration history and one migration path, the same bundled and standalone. From its SQLite port ([#541](https://github.com/burdick-dev/prism3d/issues/541)) it keeps them for both databases ([ADR 0007](0007-schema-migrations.md)). This is not a conversion procedure for existing installations.
- It applies its own pending migrations before serving requests and refuses to start if one fails.
- No foreign key points into or out of its tables from another app. A printer, a job or a project is held as that app's id. Machine job identity, measured usage and positions arrive through the Machines contract ([#535](https://github.com/burdick-dev/prism3d/issues/535)), as [ADR 0010](0010-running-services.md#what-535-537-and-569-implement) specifies. Filament alone resolves historical occupancy to spools, applies corrections and writes the inventory ledger. It tolerates an id whose record Machines no longer has; ambiguous occupancy remains unassigned for review.

Today, until [#539](https://github.com/burdick-dev/prism3d/issues/539), Filament still shares a database with `prism3d` when bundled. It records its migrations in `_filament_migrations`, and `printers` and `job_events` still hold foreign keys to its tables. It also reads and writes printer tables. Deleting a spool with a replacement updates `job_events.spool_id`. Recent prints and print usage join `jobs`, `job_events` and `job_usage`. AMS and external places take their names from `printers`. Only the bundle runs `0012`, a repair for historical AMS pairs. [#537](https://github.com/burdick-dev/prism3d/issues/537) and #539 remove all of these, as [ADR 0010](0010-running-services.md#what-535-537-and-569-implement) lists. Until then the [migration notes](../../crates/filament-service/migrations/README.md) describe the two paths, and switching between them on an existing database is refused.

**One origin:**
- Keep one public origin behind the distribution's trusted ingress. The host serves the [shell document](0008-frontend-composition.md#routes-and-engines) for `/filament` and other installed pages. Filament registers its assets, `/api/filament/` and `/spoolman/` on the application's router. Modules do not publish separate ports.
- Keep `/library`, `/workspace`, the legacy `/projects` paths and `/api/projects/` behind their [existing profile check](#distinguish-workshop-admission-from-a-signed-in-profile) when Projects is present.

**Sign-in:**
- ~~`prism3d` answers one session check: `GET /api/session/check` returns 204 when the caller is let in, the same rule as its own API, and 401 when not.~~
- ~~For every request to `/filament`, `/api/filament/`, `/projects` and `/api/projects/`, the proxy asks that check first, passing the caller's cookies. It forwards the request only on 204.~~
- Today's separate listeners trust `X-Prism3D-Profile` only from the proxy after its session check, never from the caller. Within the application, the host passes a verified identity through the contract, not through a caller-controlled header. Sharing a process grants no permissions.
- The target is that in every release the filament service has no sign-in, identity provider or session key of its own: the host has them, and on Compose and Helm the host runs the shared sign-in implementation. One interim exception stands until [#566](https://github.com/burdick-dev/prism3d/issues/566) splits the host out: standalone Filament on Compose and Helm runs that shared implementation inside the filament service ([ADR 0022](0022-filament-product.md)). Bundled Filament never does. A Home Assistant App accepts [verified ingress identity only](0004-oidc-sign-in.md#home-assistant-apps). Filament by Prism3D has the host and no printer service, so the routes above never make Filament depend on Printers.
- `/spoolman/` skips the session check. The filament service checks its client-IP allowlist there, using the client address the proxy reports (ADR 0014).
- `/api/filament/v1/` skips the session check too. Its clients are integrations, not people: the filament service checks the client-credentials tokens it issued itself ([ADR 0021](0021-public-filament-api.md)).

### Consequences

- Good, because inventory can run and be tested without machine sessions.
- Good, because only the host needs human session cookies or provider secrets.
- Good, because the Spoolman API's allowlist and the app's sign-in each have a single place where they are enforced.
- Bad, because deploying a new Filament build in the bundle restarts the whole application.
- Bad, because what Filament shows from printers arrives through a contract and a change feed, not a join.

### Confirmation

- Compose publishes only the proxy's port.
- An end-to-end test signs in through the proxy, reaches the filament API, and is refused without a session. A test shows `/spoolman/` refusing an address that is not on the allowlist, and one shows an `X-Prism3D-Profile` sent by the caller never reaching the filament service.
- Review rejects a sign-in, session key or identity table read in the printer service, in the bundled filament service, and, once [#566](https://github.com/burdick-dev/prism3d/issues/566) has split the host out, in the standalone filament service too. Until then standalone Filament may run the shared sign-in implementation, and nothing else of its own. Review also rejects a migration or query in another app that names a filament table, a filament migration or query that names another app's table, a foreign key between apps, and a migration that runs only bundled or only standalone.

## Pros and Cons of the Options

### A Filament module with its own database and a host-verified caller

- Good, because sign-in has one owner, as ADR 0008 asks.
- Good, because registration rather than a network hop connects Filament to the rest of the bundle.
- Bad, because tests must enforce isolation within the shared process.

### Filament reading session cookies and identity tables itself

- Good, because no proxy check is needed for each request.
- Bad, because the session key and the identity tables would have a second reader, and a change to sign-in would need both modules changed.

### A separate Filament process behind the proxy

- Good, because inventory could restart independently of machine sessions.
- Bad, because it adds routing and service authentication to run the same operations in the bundle.

## More Information

- #123 sets out the filament service. #10, #11 and #12 are its parts.
- ADR 0004, ADR 0006, ADR 0007, ADR 0008, ADR 0010 and ADR 0014 set sign-in, packaging, migrations, the origin, the services and the Spoolman API.
- SQLx 0.9 lets a migrator use a history table other than `_sqlx_migrations`.
- [#566](https://github.com/burdick-dev/prism3d/issues/566) extracts the shared host implementation, not a second executable.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

~~None.~~

### Distinguish workshop admission from a signed-in profile

> `prism3d` answers one session check: `GET /api/session/check` returns 204 when the caller is let in, the same rule as its own API, and 401 when not.
>
> For every request to `/filament`, `/api/filament/`, `/projects` and `/api/projects/`, the proxy asks that check first, passing the caller's cookies. It forwards the request only on 204.

The proxy still passes cookies only to the host and forwards requests only on 204. Ordinary Filament requests use `/api/session/check` for workshop admission. Filament client management additionally requires workshop-wide sign-in (ADR 0021). Projects pages and APIs use `/api/session/profile`: they always need a valid session, even when the workshop is open. A signed-in visitor can use private project data without requiring everyone else to sign in to the workshop. A missing or invalid session returns 401; the proxy redirects page requests to sign-in and preserves the requested destination.

### Mount Filament in the separated workshop

> Today, until [#539](https://github.com/burdick-dev/prism3d/issues/539),
> Filament still shares a database with `prism3d` when bundled.

The Machines–Filament boundary cutover ([#537](https://github.com/burdick-dev/prism3d/issues/537))
mounts Filament in `prism3d` and gives it a dedicated PostgreSQL pool. Host
admits the same private document and inventory routes directly. The proxy
passes caller addresses over its private ingress socket; it does not
authenticate Filament sessions or route owner-contract calls. The public
Filament and Spoolman routes keep their existing admission rules. Projects
still uses the proxy's profile gate.

The mounted path does not execute shared-workshop migration steps or adopt
a legacy database. See the [cutover and history notes](../development/machines-filament-cutover.md).
#539 still owns the generalized migration path across all owners.

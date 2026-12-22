# Run the filament service as its own program behind one proxy

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-11

## Context and Problem Statement

ADR 0010 makes the filament service a separate program and the only writer of places, spools and drying entries. ADR 0008 serves every frontend from one origin, with sign-in owned by the shell. When this record was written, only the `prism3d` server ran. It served the web app itself, it owned sign-in, and its first migration had created the spool tables. The `filament` crate was an empty library.

Before the filament service is built (#123), four things need a rule. Where does its code live? How does it migrate tables that another program's migration created? How do two programs share one origin? How does the filament service know a caller is signed in?

## Decision Drivers

- One writer for each table (ADR 0010).
- A shipped migration is never edited (ADR 0007).
- One origin, and no second sign-in (ADR 0004, ADR 0008).
- The Spoolman-compatible API uses no sign-in, and trusts only the client address the ingress reports (ADR 0014).
- Compose and Helm run the same set of programs (ADR 0006).
- The `filament` library holds no HTTP or storage code.

## Considered Options

- A `filament-service` program with its own migration history, behind a proxy that checks the session with the host
- The same program, with the filament service reading the session cookie and the identity tables itself
- The filament code as a module inside the `prism3d` program until it needs to move

## Decision Outcome

Chosen option: "A `filament-service` program with its own migration history, behind a proxy that checks the session with the host", because each program keeps one job, and sign-in stays in one place.

This record was written when the `prism3d` server was both the host and the printer service. The host is now its own piece, part of every release, and the printer service is a peer of the filament service ([ADR 0010](0010-running-services.md)). The host answers the session check for every service, the printer service included. Until [#566](https://github.com/burdick-dev/prism3d/issues/566) splits the host out, the `prism3d` server still holds both.

The filament service backs the Filament app. A frontend app does not need a service of its own, so this record is a rule for the filament service, not a pattern every app must repeat.

**The program:**
- A `filament-service` crate builds the filament service. It owns the filament HTTP API, the Spoolman-compatible API, and the storage of places, spools, tags and drying entries.
- The `filament` crate stays a library of spool rules with no HTTP or storage. It is shared code: the filament service and the printer service may both use it.
- The filament service also serves the filament app's build at `/filament` (ADR 0008).

**Migrations:**

These rules describe today's shared database, where `prism3d` is the program that holds the printer service. [#533](https://github.com/burdick-dev/prism3d/issues/533) gives each data-owning backend its own database, and [#534](https://github.com/burdick-dev/prism3d/issues/534) rewrites this section.

- The filament service keeps its migrations in its own folder and records them in its own history table, `_filament_migrations`, in the shared database. `prism3d` keeps `_sqlx_migrations`.
- Each program applies its own pending migrations before it listens, and refuses to start if one fails (ADR 0007).
- The places, spools, drying-entry and drying-entry-spool tables that `0001_workshop.sql` created belong to the filament service. Its migrations change them. `prism3d`'s migrations no longer do.
- The foreign keys from `printers` and `job_events` to those tables stay. A new link from one program's table to the other's is stored as an id without a foreign key.
- In an empty standalone database, Filament first creates its four original tables and indexes with its own `0000` baseline. Both paths use the same SQLx history name and shared migrations. Only the bundle runs `0012`, a repair for historical AMS pairs that updates `printers`. Do not rewrite shipped migrations, fabricate history or install placeholder workshop tables. Reject switching migration paths on an existing database. See the [migration notes](../../crates/filament-service/migrations/README.md).

**One origin:**
- A proxy is the only way in. It sends `/filament`, `/api/filament/` and `/spoolman/` to the filament service, `/library`, `/workspace`, the legacy `/projects` paths and `/api/projects/` to the project service ([ADR 0023](0023-project-app.md); [ADR 0008](0008-frontend-composition.md#two-destinations-in-the-projects-frontend) lists the routes), the printer service's API to the printer service, and sign-in, the session checks, configuration and the shell to the host. [#566](https://github.com/burdick-dev/prism3d/issues/566) sets the printer service's paths.
- The filament service, the `project-service` and the printer service are reachable only through the proxy. Their ports are not published.
- Compose runs the proxy as Caddy. A Helm chart, when it exists, uses the cluster's ingress with the same routes and the same session check.

**Sign-in:**
- ~~`prism3d` answers one session check: `GET /api/session/check` returns 204 when the caller is let in, the same rule as its own API, and 401 when not.~~
- ~~For every request to `/filament`, `/api/filament/`, `/projects` and `/api/projects/`, the proxy asks that check first, passing the caller's cookies. It forwards the request only on 204.~~
- The check's 204 carries the signed-in profile's id in `X-Prism3D-Profile` ([ADR 0004](0004-oidc-sign-in.md)). The proxy removes any `X-Prism3D-Profile` the caller sent and forwards the check's, so the service knows whose settings to use, such as "Show developer tools". Each service trusts that header only because it is reachable only through the proxy.
- The target is that in every release the filament service has no sign-in, identity provider or session key of its own: the host has them, and on Compose and Helm the host runs the shared sign-in implementation. One interim exception stands until [#566](https://github.com/burdick-dev/prism3d/issues/566) splits the host out: standalone Filament on Compose and Helm runs that shared implementation inside the filament service ([ADR 0022](0022-filament-product.md)). Bundled Filament never does. A Home Assistant App accepts [verified ingress identity only](0004-oidc-sign-in.md#home-assistant-apps). Filament by Prism3D has the host and no printer service, so the routes above never make Filament depend on Printers.
- `/spoolman/` skips the session check. The filament service checks its client-IP allowlist there, using the client address the proxy reports (ADR 0014).
- `/api/filament/v1/` skips the session check too. Its clients are integrations, not people: the filament service checks the client-credentials tokens it issued itself ([ADR 0021](0021-public-filament-api.md)).

### Consequences

- Good, because a filament change does not restart printer sessions.
- Good, because the filament service never handles a session cookie or a provider secret.
- Good, because the Spoolman API's allowlist and the app's sign-in each have a single place where they are enforced.
- Bad, because Compose gains a proxy, and every filament request costs one extra call to the host.
- Bad, because the filament service trusts whatever the proxy forwards, so a published filament-service port would bypass sign-in.
- Bad, because two programs migrate one database, and the existing cross-program foreign keys tie their tables together.

### Confirmation

- Compose publishes only the proxy's port.
- An end-to-end test signs in through the proxy, reaches the filament API, and is refused without a session. A test shows `/spoolman/` refusing an address that is not on the allowlist, and one shows an `X-Prism3D-Profile` sent by the caller never reaching the filament service.
- Review rejects a sign-in, session key or identity table read in the printer service, in the bundled filament service, and, once [#566](https://github.com/burdick-dev/prism3d/issues/566) has split the host out, in the standalone filament service too. Until then standalone Filament may run the shared sign-in implementation, and nothing else of its own. Review also rejects a `prism3d` migration that changes a filament table, a filament migration recorded in `_sqlx_migrations`, and a new foreign key between the two programs' tables.

## Pros and Cons of the Options

### A `filament-service` program with its own migration history, behind a proxy that checks the session with the host

- Good, because sign-in has one owner, as ADR 0008 asks.
- Good, because the same routes and check map onto a Kubernetes ingress.
- Bad, because the proxy is one more piece to run.

### The same program, with the filament service reading the session cookie and the identity tables itself

- Good, because no proxy check is needed for each request.
- Bad, because the session key and the identity tables would have a second reader, and a change to sign-in would need both programs changed.

### The filament code as a module inside the `prism3d` program until it needs to move

- Good, because it is the least work now.
- Bad, because it contradicts ADR 0010, and moving it out later repeats the work.

## More Information

- #123 sets out the filament service. #10, #11 and #12 are its parts.
- ADR 0004, ADR 0006, ADR 0007, ADR 0008, ADR 0010 and ADR 0014 set sign-in, packaging, migrations, the origin, the services and the Spoolman API.
- SQLx 0.9 lets a migrator use a history table other than `_sqlx_migrations`.
- Look at this again when the Helm chart is written, and when [#566](https://github.com/burdick-dev/prism3d/issues/566) makes the host its own program on the origin.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

~~None.~~

### Distinguish workshop admission from a signed-in profile

> `prism3d` answers one session check: `GET /api/session/check` returns 204 when the caller is let in, the same rule as its own API, and 401 when not.
>
> For every request to `/filament`, `/api/filament/`, `/projects` and `/api/projects/`, the proxy asks that check first, passing the caller's cookies. It forwards the request only on 204.

The proxy still passes cookies only to the host and forwards requests only on 204. Ordinary Filament requests use `/api/session/check` for workshop admission. Filament client management additionally requires workshop-wide sign-in (ADR 0021). Projects pages and APIs use `/api/session/profile`: they always need a valid session, even when the workshop is open. A signed-in visitor can use private project data without requiring everyone else to sign in to the workshop. A missing or invalid session returns 401; the proxy redirects page requests to sign-in and preserves the requested destination.

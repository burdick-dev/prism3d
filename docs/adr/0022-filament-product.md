# Ship the filament app bundled with Prism3D or on its own

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-15

## Context and Problem Statement

The filament service is already its own program with its own migrations ([ADR 0015](0015-filament-service-process.md)), and the filament app is its own build at `/filament` ([ADR 0008](0008-frontend-composition.md)). But it only runs inside Prism3D: Prism3D's proxy checks every request with Prism3D's session, Prism3D stores sign-in, and the filament app has no settings of its own.

A spool library is useful without printers connected to Prism3D, for instance as a Spoolman replacement for Klipper and OctoPrint. Is the filament app part of Prism3D only, or can it also be a product of its own, and what does it use for sign-in and settings when it is?

## Decision Drivers

- One repository. A second product must not mean a second codebase.
- One sign-in system to keep secure. The app stores no passwords ([ADR 0004](0004-oidc-sign-in.md)).
- The public filament API ([ADR 0021](0021-public-filament-api.md)) works the same in both, with tokens the filament service issues.
- Bundled, a person signs in once and finds settings in one place.
- Each setting is stored by the service that acts on it ([ADR 0011](0011-settings.md)).

## Considered Options

- One repository, two products: the filament app bundled with Prism3D, or on its own with its own sign-in and settings
- Part of Prism3D only
- A Prism3D profile that runs without the printer service
- A separate product in its own repository

## Decision Outcome

Chosen option: "One repository, two products: the filament app bundled with Prism3D, or on its own with its own sign-in and settings", because people who only want a spool library can have one, while Prism3D users keep one sign-in and one settings screen.

**Two products:**
- Prism3D includes the filament app, as today.
- The filament product is the filament service and the filament app, released on their own, with Postgres and an ingress. It has no printer service.
- Both come from this repository and the same crates and build.

**Bundled with Prism3D:**
- The bundle is one sign-in. A person signs in to Prism3D once, and moving from the workshop to filament never asks again. The filament app trusts the bundle's session: the proxy checks it with `prism3d`, as [ADR 0015](0015-filament-service-process.md) describes.
- The filament app uses Prism3D's settings screen.
- Filament settings, such as the `/spoolman` allowlist, API clients and "Show developer tools", are stored by the filament service and shown in Prism3D's settings screen.

**On its own:**
- The filament product signs people in itself, with its own profiles, passkeys and codes, and any providers its own deployment configuration lists, as [ADR 0004](0004-oidc-sign-in.md) describes for Prism3D, and no local passwords.
- Its sign-in is the same code as Prism3D's, kept in one library both programs use. Bundled, the filament service leaves sign-in to the bundle; on its own, it runs that code.
- The filament product answers its own session check, and its ingress uses it the way Prism3D's proxy uses `prism3d`'s. As bundled, `/spoolman/` and `/api/filament/v1/`, the token endpoint included, skip the session check: the filament service checks the allowlist and its own client tokens there ([ADR 0015](0015-filament-service-process.md)).
- Its settings screen shows the filament settings.
- The printer features are absent: AMS updates, usage from Prism3D's jobs, and printers as places. So are place climate readings, which come through Prism3D's Home Assistant connection: a shelf or cabinet shows no climate. The public API and `/spoolman` work the same, so usage still comes from Klipper, OctoPrint, Home Assistant and other clients.

**What both must keep true:**
- The filament service reads Prism3D's printer tables only when they are there. With no printer service, every read of `jobs`, `job_usage` or printer places finds nothing, and nothing fails.
- The filament service's migrations never need Prism3D's. A link to a Prism3D table is an id without a foreign key, as [ADR 0015](0015-filament-service-process.md) already requires.
- The filament service knows which product it runs in from its configuration, not by probing.

### Consequences

- Good, because a spool library, Spoolman-compatible, can run without Prism3D.
- Good, because bundled users see no difference: one sign-in, one settings screen.
- Good, because there is still one codebase, one sign-in implementation and one public API.
- Good, because bundled users sign in once for the workshop and filament.
- Bad, because the filament product needs its own session check and settings screen, and the sign-in code has to live in a library both programs use.
- Bad, because a standalone filament product, like Prism3D, needs HTTPS at a domain name, or `localhost`, before it can require sign-in.
- Bad, because each filament feature that uses printers has to work, or be hidden, without them.

### Confirmation

- The filament product starts and passes its tests with no printer service and none of `prism3d`'s tables.
- Bundled, the filament service has no sign-in of its own, and a signed-in person is never asked again on `/filament`. Standalone, it signs people in as [ADR 0004](0004-oidc-sign-in.md) describes, through the shared sign-in library, with no local passwords.
- Review rejects a filament-service migration that depends on a `prism3d` migration, and a printer feature that fails rather than being absent without the printer service.

## Pros and Cons of the Options

### One repository, two products

- Good, because it reaches people who only want a spool library.
- Good, because bundled stays simple.
- Bad, because there is a second set of sign-in and settings screens to build.

### Part of Prism3D only

- Good, because there is one product, one sign-in and one settings screen, and nothing else to build.
- Bad, because the spool library only helps people who run Prism3D.

### A Prism3D profile that runs without the printer service

- Good, because it is one product with one settings screen, and the spool library can run without printers.
- Bad, because a person who wants a spool library still installs and configures Prism3D.

### A separate product in its own repository

- Good, because it has the widest reach as a product of its own.
- Bad, because two repositories drift, and the printer integration becomes an API between them instead of shared code.

## More Information

- [ADR 0004](0004-oidc-sign-in.md), [ADR 0011](0011-settings.md) and [ADR 0015](0015-filament-service-process.md) describe the bundled case. This record adds the standalone case beside it.
- [ADR 0021](0021-public-filament-api.md) is the public API both products serve.
- How the filament product is packaged and released belongs with #16.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.

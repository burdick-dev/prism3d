# Ship the filament app bundled with Prism3D or on its own

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-15

## Context and Problem Statement

Today Filament runs as a separate program, with its own web build at `/filament` ([ADR 0008](0008-frontend-composition.md)). The target is one [Filament module](0015-filament-service-process.md) that the standalone and bundled executables both register.

A spool library is useful without printers connected to Prism3D, for instance as a Spoolman replacement for Klipper and OctoPrint. Is the filament app part of Prism3D only, or can it also be a product of its own, and what does it use for sign-in and settings when it is?

## Decision Drivers

- One repository. A standalone product must not mean a second codebase.
- One sign-in system to keep secure. The app stores no passwords ([ADR 0004](0004-oidc-sign-in.md)).
- The public filament API ([ADR 0021](0021-public-filament-api.md)) works the same in both, with tokens the filament service issues.
- Bundled, a person signs in once and finds settings in one place.
- Each setting is stored by the service that acts on it ([ADR 0011](0011-settings.md)).

## Considered Options

- One Filament implementation, bundled with Prism3D or hosted independently
- Part of Prism3D only
- A Prism3D profile that runs without the printer service
- A separate product in its own repository

## Decision Outcome

Chosen option: **one Filament implementation, bundled with Prism3D or hosted independently**. A person who only wants inventory can install **Filament by Prism3D**. In **Prism3D**, Filament remains part of the workshop. These are two ways to use Filament, not two inventories to synchronize. See [all four releases and their distributions](0006-helm-and-compose.md#product-and-distribution-are-separate-choices).

Filament by Prism3D is the host, the Filament app and the Settings app ([ADR 0010](0010-running-services.md)). The host is the same piece in every release. It supplies sign-in, shared configuration and the shell, so Filament does not carry a host of its own. Filament's own settings stay with the filament service ([ADR 0011](0011-settings.md)).

**In both products:**
- The same service is the only writer of inventory. The same web build serves catalog, stock, places, purchases, imports, labels, tags and drying. Select the host explicitly in deployment configuration. A missing table, failed request or disconnected service never changes product or grants access.
- Compose the same navigation and settings components from the configured capabilities and the person's grants. Omit unavailable areas and their requests, not just their navigation links. A configured service that is down is unavailable, not uninstalled.
- Storage climate and [automatic drying](0028-drying-sessions.md) use [bound device capabilities](0011-settings.md#device-providers). Home Assistant is the first provider. Inventory, manual entry and assisted timers still work without sensors. The host also runs [personal AI connections for invoice imports](0027-one-ai-provider.md).

**Bundled with Prism3D:**
- The host supplies the verified identity and holds the shared configuration. The Settings app is the screen that edits it, and it is not where configuration is stored. Moving to Filament never prompts again. The bundled service does not own a second login, provider secret or session store ([ADR 0015](0015-filament-service-process.md)).
- Printer places, AMS moves and drying, and job consumption stay integrated. Keep existing accounting and history when upgrading.

**On its own:**
- Run a single executable with the host, [Storage](0029-managed-storage.md), [Observations](0013-sampled-readings.md) and Filament modules behind ingress. Include the Filament and Settings screens. Filament's database is SQLite unless it is given Postgres ([ADR 0001](0001-runtime-baseline.md)). Open directly to inventory with add and import paths. General and Filament settings do not require Printers, Projects, Production, an object storage server or search services.
- On Compose and Helm, the host runs the shared [sign-in implementation](0004-oidc-sign-in.md) and session check with this installation's own profiles and grants. Until the host is split out ([#566](https://github.com/burdick-dev/prism3d/issues/566)), the filament service runs that implementation itself. Keep passkeys, configured providers, bootstrap, last-Admin protection and recovery. Never transfer personal credentials automatically.
- As a [Home Assistant App](0004-oidc-sign-in.md#home-assistant-apps), use only the verified ingress identity. Offer neither a local login nor a manual Home Assistant connection.
- Start against an empty database using the [standalone baseline](0015-filament-service-process.md). Do not execute printer joins, job-event writes or printer workers. Omit printer slots, AMS discovery and Prism3D job reconciliation. Preserve usage and drying reported by external clients.

**Integration boundary:** Keep [versioned operations, permanent codes and client-scoped usage reports](0021-public-filament-api.md) independent of human sessions. Spoolman retains its address allowlist. Do not introduce cross-service foreign keys. Connecting Prism3D to a remote inventory, multi-household ownership, lending and rentals are deferred. Do not add a second provider or synchronization layer for them.

### Consequences

- Good, because a spool library, Spoolman-compatible, can run without Prism3D.
- Good, because bundled users see no difference: one sign-in, one settings screen.
- Good, because there is still one codebase, one local sign-in implementation and one public API.
- Bad, because the host must supply identity and configuration, and the Settings app its screens, without the workshop, and each entry path needs its own authorization tests.
- Bad, because local passkeys need HTTPS at a domain name or `localhost`.
- Bad, because each filament feature that uses printers has to work, or be hidden, without them.

### Confirmation

- The filament product starts and passes its tests with no printer service and none of `prism3d`'s tables.
- Exercise browser and direct API access in both products. Test required and open local admission, Home Assistant ingress, revocation, integration credentials and failure of the identity provider. Verify the bundle still accounts for printer use once.
- Restore populated inventory and check history, tags, codes and scanned links. Verify a disconnected sensor does not prevent inventory use or complete a drying session.

## Pros and Cons of the Options

### One Filament implementation, bundled or independent

- Good, because it reaches people who only want a spool library.
- Good, because bundled stays simple.
- Bad, because the shared screens must work with and without workshop capabilities.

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
- [#478](https://github.com/burdick-dev/prism3d/issues/478) tracks delivery, including Compose and Helm (#16) and the Home Assistant App (#497).

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.

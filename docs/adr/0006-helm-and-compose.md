# Distribute four releases through Compose, Helm and Home Assistant

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

How can people install the whole workshop or just the part they need without maintaining a different application for each host?

## Decision Drivers

- The maintainer runs Kubernetes. Other people will not.
- One process must own the printer connections in either environment.
- A sandbox should be easy to start without a cluster.
- Integration tests already use disposable databases. A sandbox is not that test.
- A Home Assistant App should not have to run a database server.

## Considered Options

- One release per product, each the host plus a chosen set of apps, packaged for Compose, Helm and Home Assistant
- Kubernetes only
- Docker Compose only

## Decision Outcome

Chosen option: **one release per product, each the host plus a chosen set of apps, packaged for Compose, Helm and Home Assistant**. The host can supply different identity and connection mechanisms without changing who owns the data.

### Product and distribution are separate choices

A release is the host plus a chosen set of apps ([ADR 0010](0010-running-services.md)). There are four:

| Release | Apps | For |
|---|---|---|
| **Printers by Prism3D** | Printers, Settings, Help | Watching and controlling every printer, with cameras and history, while desktop slicers send the jobs |
| **Filament by Prism3D** | Filament, Settings, Help | A spool inventory |
| **Projects by Prism3D** | Projects, Settings, Help | Files kept together across their life, from CAD source to sliced file, with discovery and import |
| **Prism3D** | Printers, Filament, Projects, Production, Automations, Settings, Help | The full workshop |

[Automations](0010-running-services.md#user-defined-automations) ships in Milestone 1. Its availability in the three standalone releases is still to be specified under [#585](https://github.com/burdick-dev/prism3d/issues/585). Built-in behavior such as automatic drying in standalone Filament does not depend on the editor.

Every release includes the host, which supplies sign-in, shared configuration and the shell, and the Settings app, which shows the sections its installed apps contribute. The two are different things: the host holds configuration and each service stores what it acts on ([ADR 0011](0011-settings.md)), while Settings is only the screens that edit it. Production is only in Prism3D, because it needs both Projects and Printers.

These are distribution targets, not a list of released packages. Each release is offered through Docker Compose, Helm and a Home Assistant App, with the same domain code and data model in all three.

The full bundle does not depend on three separately installed products. Each release registers only its selected modules. Sharing a [migration path](0007-schema-migrations.md) does not automatically join installations, merge profiles or import history. Today standalone Filament still refuses to switch to bundled migrations in place ([ADR 0015](0015-filament-service-process.md)).

Home Assistant, Compose and Helm all start **one Prism3D application executable per release** ([ADR 0010](0010-running-services.md)). The current multi-service Compose stack is not the target. Ingress, optional Postgres, object storage and external tools are not application modules. No package requires an internal message broker. Keep one active application instance for a workshop; an upgrade must not create overlapping machine sessions, even on Postgres.

A Home Assistant App packages the same release behind Supervisor ingress, not an unauthenticated web port. In every release's App, [Home Assistant supplies identity](0004-oidc-sign-in.md#home-assistant-apps) and, where needed, [access to Home Assistant Core](0011-settings.md#home-assistant-connection-and-device-bindings). The App must support the ingress path prefix for navigation, assets, uploads and streams. Persistent data must survive upgrades and be recoverable from a documented backup, including any required database or external file store.

### Databases in every package

Every package starts every data-owning app on SQLite, with no database server ([ADR 0001](0001-runtime-baseline.md)). Each app takes its own Postgres setting, so one app may use SQLite beside another on Postgres. Two apps whose code runs in one program still have a database each.

Each installation registers [Observations](0013-sampled-readings.md) once, including standalone releases. Its database follows the same migration, storage and backup rules as the other owners. It needs no time-series server, database extension or external collector. Separate installations do not share a store.

Provide [Storage](0029-managed-storage.md) with a dedicated persistent directory for managed files. The current Compose workshop provisions RustFS for Projects. The target default needs no object server. Mounted network storage and S3-compatible buckets are optional file destinations, never locations for live SQLite databases. Back up the files as well as the records that refer to them.

Under the [proposed SQLite policy](0001-runtime-baseline.md#decision-outcome), each app's SQLite file sits in a place of its own on local persistent storage: the App's data folder, a Compose volume, or a Helm volume mounted by one pod. It never sits on a network share. One process owns the file, and an upgrade stops the old process before the new one opens it, as Helm's recreate strategy does.

Postgres, object storage, identity providers and optional [OpenTelemetry export](0001-runtime-baseline.md#operational-telemetry) are deployment configuration, not a cluster API. The [current alpha](../../deploy/alpha/deployment.md#workshop-profiles-and-health) can start an optional health collector in Compose and Helm. The target is for Prism3D to export directly to an operator's destination. No distribution bundles or requires a collector or observability platform in that design. Exporter connectivity is not a startup, readiness or liveness check.

Aurora may later install the chart. That installation is not the definition of the release.

Compose is the sandbox for running a release. It is not the database behind `cargo test`.

### Snapshots for external backup tools

For Milestone 1, **Prism3D provides consistent snapshots, not a backup service**. Each package documents how an external tool can request a snapshot, identify when it is ready, copy it and release it. The operator's tooling handles scheduling, independent copies, encryption, retention and restore. Evaluate native backup and restore later. A snapshot on the original volume is not an independent backup.

The host coordinates a recovery point across the installed modules. Each owner produces its own consistent database image using SQLite's online backup API or a consistent Postgres export. Never copy a live SQLite file directly. Coordinate the database views with [Storage's file inventory](0029-managed-storage.md#snapshot-handoff) so a committed reference cannot outlive the bytes the snapshot identifies. Independently timed dumps alone do not establish a common recovery point.

Publish a versioned manifest only when the set is ready. Identify the release, snapshot ID, included modules, schema versions, database images, managed file versions and integrity checks. List any external data and deployment keys the operator must preserve separately, not secret values. Protect snapshot access like the underlying private data. A failed or interrupted capture must not appear ready.

Document and test recovery into a fresh installation using external tools and the matching keys and files ([#544](https://github.com/burdick-dev/prism3d/issues/544)). If one owner is restored to a different point, [reconcile gaps](0010-running-services.md#when-an-app-is-absent-or-restored) rather than assuming the stores agree. Never replay an equipment command or start a second machine-session owner to verify recovery.

### Consequences

- Good, because a person can run the workshop without a cluster.
- Good, because a person can select a standalone release without deploying the rest.
- Good, because a sandbox can start from Compose without touching a live cluster.
- Bad, because an application restart affects every included module.
- Bad, because four releases on three targets are twelve installs to check.
- Good, because no package needs a database container or server by default.
- Bad, because each package must document snapshot handoff, external recovery and the Postgres opt-in for each owner.
- Bad, because restoring one app alone can leave it behind the others, which then have to reconcile.

### Confirmation

Exercise snapshot handoff on SQLite and Postgres while writes are active. Interrupt capture and verify that the tool sees no ready snapshot. Recover a completed set with external tools and verify database references, managed bytes and credential access. Missing files or keys must be reported, not silently replaced.

Check clean install, upgrade, restore and the applicable access boundary for each package. Verify that Printers, Filament and Projects each install and run without the other apps, and that Production is offered only when Projects and Printers are both present. Review rejects a change that makes Kubernetes objects the workshop database, adds a second connection owner, replaces the Testcontainers Postgres with the Compose sandbox, makes a database server a requirement of any package's default install, or points two apps at one database.

## Pros and Cons of the Options

### One release per product, each the host plus a chosen set of apps, packaged for Compose, Helm and Home Assistant

- Good, because Kubernetes remains available without becoming a requirement.
- Bad, because packages can drift if a setting is added to only one.

### Kubernetes only

- Good, because the maintainer's cluster would be the only runtime to document.
- Bad, because everyone else would need a cluster, and a sandbox would be heavier than the test.

### Docker Compose only

- Good, because the sandbox and the documented install would be the same file.
- Bad, because the maintainer's Kubernetes install would be an unofficial translation.

## More Information

[#16](https://github.com/burdick-dev/prism3d/issues/16) covers Compose and Helm for the workshop and Filament. [#478](https://github.com/burdick-dev/prism3d/issues/478) covers standalone Filament, including its Home Assistant App. The [full workshop App](https://github.com/burdick-dev/prism3d/issues/499) and [Projects distributions](https://github.com/burdick-dev/prism3d/issues/500) are independent deliverables. [#567](https://github.com/burdick-dev/prism3d/issues/567) covers Printers by Prism3D.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

~~None.~~

**[#539](https://github.com/burdick-dev/prism3d/issues/539):**
~~Today standalone Filament still refuses to switch to bundled migrations in place ([ADR 0015](0015-filament-service-process.md)).~~
Standalone, bundled and Supervisor ingress Filament use one fresh inventory
baseline. The Host database owns sign-in in each release. This does not turn
earlier alpha databases into supported upgrade sources.

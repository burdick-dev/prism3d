# One Rust service owns printer connections

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

How should Prism3D run, store the workshop, and learn that a print has started?

## Decision Drivers

- One process must own a printer session. Two owners will fight.
- Workshop records must stay queryable without using the cluster as the database.
- Desktop slicers already start prints.
- Service health is not part of the workshop screen.
- Watching printers must be useful with nothing else installed.
- Most people are expected to install through a Home Assistant App, where running a database server is the awkward part.
- Someone who already runs Postgres must be able to use it.
- Each backend module owns its data, even inside the same executable ([ADR 0010](0010-running-services.md#storage-and-events)).

## Considered Options

- One Rust executable per release, with a single owner for machine connections
- Split the server between Rust and Go before a boundary exists
- Store printers, jobs, and spools as Kubernetes objects
- Require Prism3D to originate every print

For each app's records:

- SQLite only
- Postgres only
- SQLite by default, and Postgres by opt-in

## Decision Outcome

Chosen option: "One Rust executable per release, with a single owner for machine connections". [ADR 0010](0010-running-services.md) describes the modules registered inside that process.

For the records, chosen option: "SQLite by default, and Postgres by opt-in", because an install needs no database server, and a workshop that wants Postgres can still have it.

Each [data owner](0010-running-services.md#storage-and-events) keeps its records in a database of its own. An app uses a SQLite file unless it is given a Postgres connection. Each app is configured on its own, so one may use SQLite beside another on Postgres. Apps given Postgres may share a server, each with its own database. Two apps whose code runs in one program still open separate databases. Only SQLite and Postgres are supported.

The [proposed SQLite storage policy](0010-running-services.md#open-questions-for-534) keeps each live file on local persistent storage with reliable locking, not on a network share. Stop the old instance before opening the files on upgrade. SQLite's WAL mode requires all users of the file to share a host. [#544](https://github.com/burdick-dev/prism3d/issues/544) tests packaging and recovery ([ADR 0006](0006-helm-and-compose.md#databases-in-every-package)). Choosing Postgres changes storage, not the number of application instances.

[ADR 0007](0007-schema-migrations.md#query-library) proposes the query library that lets one query serve both databases. [#546](https://github.com/burdick-dev/prism3d/issues/546) implements it.

The printer service implements [Machines](0010-running-services.md#machines-and-capabilities) and is the sole owner of each physical machine's connection. Sign-in and the shell belong to the host, a separate piece that every release includes. The host also owns shared configuration, while each service, the printer service included, keeps the configuration it acts on ([ADR 0011](0011-settings.md)). The printer service is a peer of the filament and project services, not the program the others hang from. [ADR 0010](0010-running-services.md) records the rule for a service, an app and a release, and names each of them. The UI is web frontends, and WebAssembly is reserved for compute. [ADR 0008](0008-frontend-composition.md) records that composition.

Helm and Docker Compose are both ways to run the service, and [ADR 0006](0006-helm-and-compose.md) records that packaging.

A desktop slicer starts a print by sending it to a printer. Prism3D observes that print. That makes the printer service worth running alone: Printers by Prism3D is the host, the Printers app and the Settings app, which watch and control every printer and record their prints while desktop slicers send the jobs ([ADR 0006](0006-helm-and-compose.md)). Sending a file from Prism3D belongs to Production, which only the full bundle includes. Go is not part of the service.

### Operational telemetry

Instrument Prism3D with **OpenTelemetry (OTel)** for operational metrics, traces and logs. Export is off by default. Operators who want it can configure an external collector or compatible backend of their choice. That system owns telemetry storage, retention, dashboards and alerts.

Export is best effort. Bound buffering and drop telemetry rather than block workshop operations. No module reads an observability backend to recover state or make a decision. For example, the duration of a sensor read is operational telemetry. The power reading and any outage needed to [detect a drying session](0028-drying-sessions.md) are workshop data, as are the [samples shown in printer history](0013-sampled-readings.md).

### Consequences

- Good, because one deployment is the only thing allowed to hold printer connections.
- Good, because workshop records and files remain available without a telemetry store.
- Good, because no package needs a database server to start.
- Bad, because every app's queries and migrations must work on two databases, and its tests run on both ([ADR 0005](0005-testing-trophy.md)).
- Bad, because the proposed SQLite policy needs local storage for each live database.
- Bad, because a second replica that also connects to printers is a bug, so the service cannot scale out naively.
- Good, because a person who only wants to watch their printers installs nothing else.
- Bad, because the screen cannot start a print until a later decision says it must.

### Confirmation

Review rejects a change that adds a second printer-connection owner, stores workshop rows as Kubernetes objects, or makes the workshop screen query the telemetry store. Review also rejects sign-in, Settings or shell code in the printer service, and a printer service that needs Filament, Projects or Production in order to start.

Verify startup, history reads and automation recovery both with export disabled and with a configured destination that stops responding.

## Pros and Cons of the Options

### One Rust executable per release, with a single owner for machine connections

- Good, because the session owner is obvious.
- Bad, because every printer protocol is implemented in this service until a later decision splits one out.

### SQLite only

- Good, because there is one dialect, one migration set and one test run, and no server to install.
- Bad, because a workshop that already runs and backs up Postgres, or runs on Kubernetes, could not use it.
- Bad, because an app that needs more than one process on its database would have nothing to move to.

### Postgres only

- Good, because it is what the apps run on today, with one dialect and one migration set.
- Bad, because every install, the Home Assistant App included, would have to run and back up a database server, and a standalone Filament would carry one for a spool list.

### SQLite by default, and Postgres by opt-in

- Good, because a fresh install of any package runs with no database server.
- Good, because a workshop can move one app to Postgres when it wants a server, without the others.
- Bad, because queries, migrations and tests are kept for two databases.

### Split the server between Rust and Go before a boundary exists

- Good, because a later piece could use a Go ecosystem if it had to.
- Bad, because the split would be a network hop with nothing yet that needs it.

### Store printers, jobs, and spools as Kubernetes objects

- Good, because the cluster would show the workshop objects directly.
- Bad, because the cluster's own database would become the workshop database.

### Require Prism3D to originate every print

- Good, because one queue would own the start.
- Bad, because the slicers already used would not be enough to print.

## More Information

Virtual printers, a browser slicer, and community-site integrations are not required by this decision. Do not copy PrintBuddy or Bambuddy source in. Learn the behavior, then implement it here.

A piece that cannot live in the Rust service needs its own ADR before Go is introduced.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.

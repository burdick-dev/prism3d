# Run the workshop as separate services

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

Which programs run, and which responsibilities stay inside one of them?

## Decision Drivers

- One owner must hold each printer connection.
- The spool has one writer, and the phone and the AMS both change it.
- The slicer, CAD, projects, and the print workflow are separate runtimes or separate writers.
- Notifications and power settings are configuration, not programs.
- Helm and Compose must describe the same set.

## Considered Options

- One process for the whole workshop
- A process per PrintBuddy module
- The services listed below, with no process for settings, notifications, or power

## Decision Outcome

Chosen option: "The services listed below, with no process for settings, notifications, or power", because the boundaries match the writers and the runtimes, and the rest is configuration.

The ingress serves one origin. Postgres is one server. Each service owns its tables. The event log is in that same server. There is no message broker.

The printer service owns the sessions, the live status, the simple controls, and the current job. It reports a tray it saw and the grams a job used. It reads Home Assistant plugs and printer sensors, and it sends notifications, from its own configuration. It is the only service that connects to a printer, and it runs as one replica.

The filament service owns places, spools, and drying entries. It is the only writer of those rows. It applies a tray observation or a filament-used event. The phone files a spool and records drying through this service.

The print workflow consumes a committed sliced-file event and asks the printer service to upload and start. It does not open a connection. [ADR 0009](0009-sliced-file-event.md) records that handoff.

Projects is the `project-service`: it owns the model-site connectors, and the stored files and their revisions ([ADR 0023](0023-project-app.md), [ADR 0024](0024-model-connectors.md)). It ships by default with the printer and filament services.

The slicer runs a slice. CAD saves a model from the browser kernel and does not slice or print. Object storage is any S3-compatible store, and RustFS is the recommended one. The event carries the object key. The slicer, CAD, object storage, and the print workflow are profiles that a deployment can omit.

Settings, notification delivery, and power readings are not processes. Sign-in is part of `prism3d` ([ADR 0004](0004-oidc-sign-in.md)), and an identity provider a deployment configures is not a process this repository runs. Obico stays an external service.

### Consequences

- Good, because a filament change does not restart the printer sessions.
- Good, because Compose can omit the slicer and the workshop still records a desktop-started print.
- Bad, because the spool tables created with the printer service now belong to the filament service, and the shipped migration is not edited to move them.
- Bad, because a start from the slicer crosses the workflow and the printer service.

### Confirmation

Review rejects a second process that opens a printer connection, a notify or power or settings process, a message broker, and a second writer of the spool.

## Pros and Cons of the Options

### One process for the whole workshop

- Good, because one deployable is smaller to operate.
- Bad, because the slicer runtime, the spool writer, and the printer session would restart together.

### A process per PrintBuddy module

- Good, because every feature could be deployed alone.
- Bad, because cameras, archives, finance, and the virtual printer would become services before they are a product.

### The services listed below, with no process for settings, notifications, or power

- Good, because each process matches a writer or a runtime.
- Bad, because Helm and Compose list more than one program.

## More Information

[ADR 0008](0008-frontend-composition.md) records the frontends. [ADR 0011](0011-settings.md) records where configuration lives. This decision does not add the chart or the Compose file.

## Amendments

~~None.~~

> The slicer, CAD, object storage, and the print workflow are profiles that a deployment can omit.

~~The slicer, CAD, object storage, and the print workflow are profiles that a deployment can omit.~~

The slicer, CAD, and print workflow are profiles that a deployment can omit. The default Compose workshop includes a private RustFS bucket for Projects. The bucket has no published port and is not a startup requirement for Workbench or Discover.

### Keep storage separate from dispatch

> The print workflow consumes a committed sliced-file event and asks the printer service to upload and start.

~~The print workflow consumes a committed sliced-file event and asks the printer service to upload and start.~~

Projects owns the bytes and access checks for both revisions and standalone artifacts. Prism3D owns production and dispatch state. A confirmed print request, not a slice or upload, supplies the durable instruction and the service-resolved storage reference [described in ADR 0009](0009-sliced-file-event.md#dispatch-requires-confirmation). Only the printer service talks to the printer. Projects works without it.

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

## Considered Options

- One Rust service, Postgres for records, and object storage for files
- Split the server between Rust and Go before a boundary exists
- Store printers, jobs, and spools as Kubernetes objects
- Require Prism3D to originate every print

## Decision Outcome

Chosen option: "One Rust service, Postgres for records, and object storage for files", because it keeps a single session owner.

The printer service is the only owner of printer connections, and printers are all it owns. Sign-in and the shell belong to the host, a separate piece that every release includes. The host also owns shared configuration, while each service, the printer service included, keeps the configuration it acts on ([ADR 0011](0011-settings.md)). The printer service is a peer of the filament and project services, not the program the others hang from. [ADR 0010](0010-running-services.md) records the rule for a service, an app and a release, and names each of them. The UI is web frontends, and WebAssembly is reserved for compute. [ADR 0008](0008-frontend-composition.md) records that composition.

Helm and Docker Compose are both ways to run the service, and [ADR 0006](0006-helm-and-compose.md) records that packaging.

A desktop slicer starts a print by sending it to a printer. Prism3D observes that print. That makes the printer service worth running alone: Printers by Prism3D is the host, the Printers app and the Settings app, which watch and control every printer and record their prints while desktop slicers send the jobs ([ADR 0006](0006-helm-and-compose.md)). Sending a file from Prism3D belongs to Production, which only the full bundle includes. The service may emit OpenTelemetry for its own health. The workshop screen does not read that telemetry. Go is not part of the service.

### Consequences

- Good, because one deployment is the only thing allowed to hold printer connections.
- Good, because records, files, and service telemetry stay in different stores.
- Bad, because a second replica that also connects to printers is a bug, so the service cannot scale out naively.
- Good, because a person who only wants to watch their printers installs nothing else.
- Bad, because the screen cannot start a print until a later decision says it must.

### Confirmation

Review rejects a change that adds a second printer-connection owner, stores workshop rows as Kubernetes objects, or makes the workshop screen query the telemetry store. Review also rejects sign-in, Settings or shell code in the printer service, and a printer service that needs Filament, Projects or Production in order to start.

## Pros and Cons of the Options

### One Rust service, Postgres for records, and object storage for files

- Good, because the session owner is obvious.
- Bad, because every printer protocol is implemented in this service until a later decision splits one out.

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

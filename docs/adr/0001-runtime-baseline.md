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

## Considered Options

- One Rust service, a WASM screen, Postgres for records, and object storage for files
- Split the server between Rust and Go before a boundary exists
- Store printers, jobs, and spools as Kubernetes objects
- Require Prism3D to originate every print

## Decision Outcome

Chosen option: "One Rust service, a WASM screen, Postgres for records, and object storage for files", because it keeps a single session owner and leaves the cluster as the place the service runs.

A desktop slicer starts a print by sending it to a printer. Prism3D observes that print. The service may emit OpenTelemetry for its own health. The workshop screen does not read that telemetry. Go is not part of the service.

### Consequences

- Good, because one deployment is the only thing allowed to hold printer connections.
- Good, because records, files, and service telemetry stay in different stores.
- Bad, because a second replica that also connects to printers is a bug, so the service cannot scale out naively.
- Bad, because the screen cannot start a print until a later decision says it must.

### Confirmation

Review rejects a change that adds a second printer-connection owner, stores workshop rows as Kubernetes objects, or makes the workshop screen query the telemetry store.

## Pros and Cons of the Options

### One Rust service, a WASM screen, Postgres for records, and object storage for files

- Good, because the session owner is obvious.
- Good, because the screen and the server can share Rust types where that helps.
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

~~None.~~

### Amendment 1

- Date: 2026-12-06

The clause "and leaves the cluster as the place the service runs" is struck.

~~and leaves the cluster as the place the service runs~~

The service still has one connection owner. Helm and Docker Compose are both ways to run it. [ADR 0006](0006-helm-and-compose.md) records that packaging.

### Amendment 2

- Date: 2026-12-06

The phrase "a WASM screen" is struck from the chosen option.

~~a WASM screen~~

The printer service is the only owner of printer connections. The workshop is more than one process. [ADR 0010](0010-running-services.md) records them. The UI is web frontends, and WebAssembly is reserved for compute. [ADR 0008](0008-frontend-composition.md) records that composition.

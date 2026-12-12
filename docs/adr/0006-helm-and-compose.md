# Run the same service with Helm or Docker Compose

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

How can Prism3D run for someone who does not use Kubernetes, without a second architecture?

## Decision Drivers

- The maintainer runs Kubernetes. Other people will not.
- One process must own the printer connections in either environment.
- A sandbox should be easy to start without a cluster.
- Integration tests already use a disposable Postgres. A sandbox is not that test.

## Considered Options

- One configuration, packaged as both a Helm chart and a Docker Compose file
- Kubernetes only
- Docker Compose only

## Decision Outcome

Chosen option: "One configuration, packaged as both a Helm chart and a Docker Compose file", because the process, the database, and the object store stay the same.

Both packages run one replica of the service. Postgres, object storage, the identity issuer, and OpenTelemetry are configuration, not a cluster API. Aurora may later install the chart. That installation is not the definition of the application.

Compose is the sandbox for running the application. It is not the database behind `cargo test`.

### Consequences

- Good, because a person can run the workshop without a cluster.
- Good, because a sandbox can start from Compose without touching a live cluster.
- Bad, because both packages must be kept on the same configuration surface.
- Bad, because neither package may scale the printer connection beyond one replica.

### Confirmation

Review rejects a change that makes Kubernetes objects the workshop database, adds a second connection owner in either package, or replaces the Testcontainers Postgres with the Compose sandbox.

## Pros and Cons of the Options

### One configuration, packaged as both a Helm chart and a Docker Compose file

- Good, because Kubernetes remains available without becoming a requirement.
- Bad, because two packages can drift if a setting is added to only one.

### Kubernetes only

- Good, because the maintainer's cluster would be the only runtime to document.
- Bad, because everyone else would need a cluster, and a sandbox would be heavier than the test.

### Docker Compose only

- Good, because the sandbox and the documented install would be the same file.
- Bad, because the maintainer's Kubernetes install would be an unofficial translation.

## More Information

The packages themselves arrive with the issue that runs one configured copy of the service. This decision does not add those files yet.

## Amendments

~~None.~~

### Amendment 1

- Date: 2026-12-06

These sentences are struck:

~~Both packages run one replica of the service.~~

~~Bad, because neither package may scale the printer connection beyond one replica.~~

Both packages run the same processes. The printer service is one replica in either package. A second replica that also connects to printers is a mistake. The other processes are not under that limit. Postgres, object storage, the identity providers, and OpenTelemetry remain configuration. Compose remains the sandbox, and it is still not the database behind `cargo test`. [ADR 0010](0010-running-services.md) names the processes. A process the deployment can omit is a profile in both packages.

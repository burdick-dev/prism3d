# Distribute three applications through Compose, Helm and Home Assistant

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

How can people install the whole workshop or just the part they need without maintaining a different application for each host?

## Decision Drivers

- The maintainer runs Kubernetes. Other people will not.
- One process must own the printer connections in either environment.
- A sandbox should be easy to start without a cluster.
- Integration tests already use a disposable Postgres. A sandbox is not that test.

## Considered Options

- One application per product, packaged for Compose, Helm and Home Assistant
- Kubernetes only
- Docker Compose only

## Decision Outcome

Chosen option: **one application per product, packaged for Compose, Helm and Home Assistant**. The host can supply different identity and connection mechanisms without changing who owns the data.

### Product and distribution are separate choices

These are distribution targets, not a list of released packages. Each row is one application, with the same domain code and data model across all three columns.

| Application | Docker Compose | Helm | Home Assistant App |
|---|---|---|---|
| **Prism3D** | Full workshop | Full workshop | Full workshop |
| **Filament by Prism3D** | Inventory | Inventory | Inventory |
| **Projects by Prism3D** | Library and Workspace | Library and Workspace | Library and Workspace |

Prism3D includes both areas. Installing it does not require installing the two standalone apps. [Filament](0022-filament-product.md) requires neither printers nor Projects. [Projects](0023-project-app.md) requires neither printers nor Filament. Both reuse their bundled services, web builds and host components. Do not start an unused workshop just to supply sign-in or Settings.

Compose and Helm run the same processes for a given application. In the full workshop, [ADR 0010](0010-running-services.md) names them. The printer service is one replica. A second replica that also connects to printers is a mistake. A process the deployment can omit is a profile in both packages.

A Home Assistant App packages the same application behind Supervisor ingress, not an unauthenticated web port. [Home Assistant supplies identity](0004-oidc-sign-in.md#home-assistant-apps) and, where needed, [access to Home Assistant Core](0011-settings.md#home-assistant-connection-and-device-bindings). The App must support the ingress path prefix for navigation, assets, uploads and streams. Persistent data must survive upgrades and be recoverable from a documented backup, including any required database or external file store.

Postgres, object storage, the identity providers, and OpenTelemetry are configuration, not a cluster API. Aurora may later install the chart. That installation is not the definition of the application.

Compose is the sandbox for running the application. It is not the database behind `cargo test`.

### Consequences

- Good, because a person can run the workshop without a cluster.
- Good, because a sandbox can start from Compose without touching a live cluster.
- Bad, because both packages must be kept on the same configuration surface.

### Confirmation

Check clean install, upgrade, restore and the applicable access boundary for each package. Verify that standalone installations work without the other products. Review rejects a change that makes Kubernetes objects the workshop database, adds a second connection owner, or replaces the Testcontainers Postgres with the Compose sandbox.

## Pros and Cons of the Options

### One application per product, packaged for Compose, Helm and Home Assistant

- Good, because Kubernetes remains available without becoming a requirement.
- Bad, because packages can drift if a setting is added to only one.

### Kubernetes only

- Good, because the maintainer's cluster would be the only runtime to document.
- Bad, because everyone else would need a cluster, and a sandbox would be heavier than the test.

### Docker Compose only

- Good, because the sandbox and the documented install would be the same file.
- Bad, because the maintainer's Kubernetes install would be an unofficial translation.

## More Information

[#16](https://github.com/burdick-dev/prism3d/issues/16) covers Compose and Helm for the workshop and Filament. [#478](https://github.com/burdick-dev/prism3d/issues/478) covers standalone Filament, including its Home Assistant App. The [full workshop App](https://github.com/burdick-dev/prism3d/issues/499) and [Projects distributions](https://github.com/burdick-dev/prism3d/issues/500) are independent deliverables.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.

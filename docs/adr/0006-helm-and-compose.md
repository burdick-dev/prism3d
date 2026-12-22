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
- Integration tests already use a disposable Postgres. A sandbox is not that test.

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
| **Printers by Prism3D** | Printers, Settings | Watching and controlling every printer, with cameras and history, while desktop slicers send the jobs |
| **Filament by Prism3D** | Filament, Settings | A spool inventory |
| **Projects by Prism3D** | Projects, Settings | Files kept together across their life, from CAD source to sliced file, with discovery and import |
| **Prism3D** | Printers, Filament, Projects, Production, Settings | The full workshop |

Every release includes the host, which supplies sign-in, shared configuration and the shell, and the Settings app, which shows the sections its installed apps contribute. The two are different things: the host holds configuration and each service stores what it acts on ([ADR 0011](0011-settings.md)), while Settings is only the screens that edit it. Production is only in Prism3D, because it needs both Projects and Printers.

These are distribution targets, not a list of released packages. Each release is offered through Docker Compose, Helm and a Home Assistant App, with the same domain code and data model in all three.

Installing Prism3D does not require installing the three smaller releases. [Printers](0001-runtime-baseline.md) requires neither Filament nor Projects. [Filament](0022-filament-product.md) requires neither printers nor Projects. [Projects](0023-project-app.md) requires neither printers nor Filament. Each reuses the services, web builds and host of the full workshop. Do not start an unused app just to supply sign-in or Settings: the host supplies identity, shared configuration and the shell, and the Settings app supplies the screens, in every release. What a release leaves out is absent, not broken. The aim is that installing that app later adds its features without reinstalling the others. One case does not meet it today: a standalone Filament database cannot move into the full Prism3D bundle in place, because Filament refuses to switch migration paths on an existing database ([ADR 0015](0015-filament-service-process.md)), and no export and import route between the two is documented. [#533](https://github.com/burdick-dev/prism3d/issues/533) plans one migration path for both, which removes that rule.

Compose and Helm run the same processes for a given release. [ADR 0010](0010-running-services.md) names them. The printer service is one replica. A second replica that also connects to printers is a mistake. A process the deployment can omit is a profile in both packages.

A Home Assistant App packages the same release behind Supervisor ingress, not an unauthenticated web port. In every release's App, [Home Assistant supplies identity](0004-oidc-sign-in.md#home-assistant-apps) and, where needed, [access to Home Assistant Core](0011-settings.md#home-assistant-connection-and-device-bindings). The App must support the ingress path prefix for navigation, assets, uploads and streams. Persistent data must survive upgrades and be recoverable from a documented backup, including any required database or external file store.

Postgres, object storage, the identity providers, and OpenTelemetry are configuration, not a cluster API. Aurora may later install the chart. That installation is not the definition of the release.

Compose is the sandbox for running a release. It is not the database behind `cargo test`.

### Consequences

- Good, because a person can run the workshop without a cluster.
- Good, because a person installs only the part they need, and adds the rest later.
- Good, because a sandbox can start from Compose without touching a live cluster.
- Bad, because both packages must be kept on the same configuration surface.
- Bad, because four releases on three targets are twelve installs to check.

### Confirmation

Check clean install, upgrade, restore and the applicable access boundary for each package. Verify that Printers, Filament and Projects each install and run without the other apps, and that Production is offered only when Projects and Printers are both present. Review rejects a change that makes Kubernetes objects the workshop database, adds a second connection owner, or replaces the Testcontainers Postgres with the Compose sandbox.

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

None.

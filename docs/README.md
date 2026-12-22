# Prism3D docs

These documents tell a developer how to work in the repository. They are not a product requirements write-up. Work items belong on the [Prism3D GitHub Project](https://github.com/orgs/burdick-dev/projects/1).

- [Development](development/README.md) covers branches, review, and what this repository refuses to store.
- [Rust](development/rust.md) and [TypeScript](development/typescript.md) are the coding guides, and [code structure](development/code-structure.md) is how code is laid out.
- [Testing](development/testing.md) covers how a test is written and how a reviewer judges one.
- [CI and tooling](development/ci.md) covers the checks, how to run them, and how workflows and build scripts are written.
- [In-process module contracts](development/module-contracts.md) documents versioned Rust boundaries and links to the inventory of current crossings.
- [Public alpha packages](guides/alpha.md) covers GHCR images and charts, Compose downloads and the first publication checklist.
- [ADRs](adr/README.md) record a decision that later code has to follow.
- [Design mandates](design/README.md) record how the workshop must behave. They are not a visual design.
- [Alpha deployment](guides/deployment.md) covers Compose, Helm, private ingress, backups and recovery for Prism3D and standalone Filament.
- Guides for whoever runs a workshop: [give it an https address](guides/https-address.md), [make the first profile](guides/first-sign-in.md), [list sign-in providers](guides/sign-in-providers.md), [set up Projects Discover](guides/discover.md), [set up Projects Library](guides/projects-library.md), [connect Moonraker, OctoPrint or Home Assistant to the spools](guides/spoolman-clients.md), and [put the workshop on your tailnet](guides/tailscale.md).

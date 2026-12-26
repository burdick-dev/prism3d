# Prism3D contributor docs

This directory is for people changing Prism3D. For help using it, see the
[user guide](https://prism3d.app/docs/help/workshop/). For integrations, see the
[developer guides and API reference](https://prism3d.app/developers/).
Work items belong on the [Prism3D GitHub Project](https://github.com/orgs/prism3d-app/projects/1).

- [Development](development/README.md) covers branches, review, and what this repository refuses to store.
- [Rust](development/rust.md) and [TypeScript](development/typescript.md) are the coding guides, and [code structure](development/code-structure.md) is how code is laid out.
- [Testing](development/testing.md) covers how a test is written and how a reviewer judges one.
- [CI and tooling](development/ci.md) covers the checks, how to run them, and how workflows and build scripts are written.
- [In-process module contracts](development/module-contracts.md) documents versioned Rust boundaries and links to the inventory of current crossings.
- [Publishing Help](development/code-structure.md#publishing-help) explains where to write a page for both the app and the site.
- [Release packaging](../deploy/alpha/README.md#maintainers-enable-publishing-only-after-approval) covers the alpha publication checklist.
- [ADRs](adr/README.md) record a decision that later code has to follow.
- [Design mandates](design/README.md) record how the workshop must behave. They are not a visual design.

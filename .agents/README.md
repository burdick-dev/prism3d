# Checkout setup

`prepare` runs for local managed checkouts. `setup` runs before Cloud Runner tasks,
including CI notifications that do not need Rust. Neither hook installs tools,
reads credentials or contacts a workshop.

For development, install the toolchain in [`rust-toolchain.toml`](../rust-toolchain.toml)
and Bun. [`just setup`](../docs/development/ci.md#local-shortcuts) checks Cargo and
rustc before installing the locked web dependencies.

# Checkout setup

`prepare` is the fast checkout hook. It does not install tools, read credentials, or contact a printer or cluster.

`setup` checks that the Rust toolchain named in `rust-toolchain.toml` is available. It does not fetch crates, because this repository has no crate yet, and it does not authorize a live workshop operation.

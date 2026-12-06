# Testing

Report the command, the result, and what it did not cover. A missing toolchain is a blocked check, not a pass.

## Today

The repository workflow runs on pull requests and on `main`:

- `sh -n .agents/prepare .agents/setup`
- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test`

`main` requires the `scripts` check. The Rust job is `rust`. Do not weaken either check to land a change.

Locally:

```sh
sh -n .agents/prepare .agents/setup
.agents/setup
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

`setup` succeeds when `cargo` and `rustc` from `rust-toolchain.toml` are on `PATH`. It does not download crates.

Printer, Home Assistant, and storage tests use fakes or disposable endpoints. A test must not talk to a live workshop.

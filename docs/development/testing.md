# Testing

Report the command, the result, and what it did not cover. A missing toolchain is a blocked check, not a pass.

## Today

The repository workflow runs `sh -n .agents/prepare .agents/setup` on pull requests and on `main`. That is a syntax check of the checkout hooks. It does not build or test an application.

Locally:

```sh
sh -n .agents/prepare .agents/setup
.agents/setup
```

`setup` succeeds when `cargo` and `rustc` from `rust-toolchain.toml` are on `PATH`. It does not download crates.

## When the first crate exists

Add these as required checks, and do not weaken them to land a change:

- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test`

Printer, Home Assistant, and storage tests use fakes or disposable endpoints. A test must not talk to a live workshop.

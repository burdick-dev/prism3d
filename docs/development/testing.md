# Testing

Report the command, the result, and what it did not cover. A missing toolchain is a blocked check, not a pass.

## Today

The repository workflow runs on pull requests and on `main`:

- `sh -n .agents/prepare .agents/setup`
- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test`

`main` requires the `scripts` and `rust` checks. Do not weaken either check to land a change.

A change that only touches documentation does not install the Rust toolchain or run `cargo fmt`, Clippy, or `cargo test`. The `rust` check still reports success, so the pull request can merge. Any other file, including a workflow, runs the Rust job. An empty diff runs it too.

Locally:

```sh
sh -n .agents/prepare .agents/setup
.agents/setup
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

`setup` succeeds when `cargo` and `rustc` from `rust-toolchain.toml` are on `PATH`. It does not download crates.

A test must not talk to a live workshop.

## Trophy

[ADR 0005](../adr/0005-testing-trophy.md) fixes the shape. Tests are wide at the integration layer.

- Unit tests cover a decision that does not touch I/O, such as a weight calculation or a QR payload.
- Integration tests run migrations and queries against a disposable Postgres started by Testcontainers. Object storage gets the same treatment when file records exist. `cargo test` starts those containers. A missing Docker daemon fails the run. It is not a skip.
- Printers, Home Assistant, ntfy, Obico, and the identity issuer use recorded fixtures and fakes. They do not get containers.
- End-to-end tests stay few. Once the HTTP service exists, a test may perform one operation against the disposable Postgres. It does not drive a browser.

The workshop-records issue introduces the shared Postgres harness. It does not build a container for every future dependency.

## Review

A review of a change looks at the tests before the prose. Reject the change when any of these are true:

- A migration, query, or object-storage call is tested only with a mock, or by inspecting a SQL string.
- An integration test is ignored or skipped because Docker is absent.
- A printer, Home Assistant, ntfy, Obico, or sign-in test starts a container for that protocol.
- A new behavior has no test at the layer above that can reject a mistake.
- A test connects to a live printer, Home Assistant, RustFS, CloudNativePG, or identity issuer.
- A record or protocol change is blocked for lack of a browser test.
- The Compose sandbox is treated as the integration database. `cargo test` uses the disposable Postgres from [ADR 0005](../adr/0005-testing-trophy.md).

Do not ask for a Testcontainers harness beyond the shared Postgres one until object storage needs it. Do not treat a green unit test of a pure function as coverage of the database.

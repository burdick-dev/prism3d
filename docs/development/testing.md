# Testing

Report the command, the result, and what it did not cover. A missing toolchain is a blocked check, not a pass.

## Today

The repository workflow runs on pull requests and on `main`:

- `sh -n .agents/prepare .agents/setup`
- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test`
- From `web/`: `bun install --frozen-lockfile`, `bun test src`, and `bunx tsc --noEmit`

`main` requires the `scripts`, `rust`, and `web` checks. Do not weaken any of them to land a change.

A documentation-only change installs neither toolchain. The `rust` and `web` checks still report success, so the pull request can merge. A change under `web/` runs the Bun checks and does not by itself run the Rust toolchain. Any other file runs Rust. A workflow change runs both. An empty diff runs both.

Locally:

```sh
sh -n .agents/prepare .agents/setup
.agents/setup
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cd web && bun install --frozen-lockfile && bun test src && bunx tsc --noEmit
```

`setup` succeeds when `cargo` and `rustc` from `rust-toolchain.toml` are on `PATH`. It does not download crates.

`docker compose up` is the local walkthrough and the runtime for the ephemeral end-to-end tests. It is not a substitute for `cargo test`, and `cargo test` does not use that database. Those browser tests are not in the suite yet. When they are, Mock Service Worker handlers describe the external HTTP APIs. The browser runs those handlers as a service worker. Moonraker and the identity issuer are the same handlers served as an HTTP server on the sandbox network, because the printer service calls them itself.

A test must not talk to a live workshop.

## Trophy

[ADR 0005](../adr/0005-testing-trophy.md) fixes the shape. Tests are wide at the integration layer.

- Unit tests cover a decision that does not touch I/O, such as a weight calculation or a QR payload.
- Integration tests run migrations and queries against a disposable Postgres started by Testcontainers. Object storage gets the same treatment when file records exist. `cargo test` starts those containers. A missing Docker daemon fails the run. It is not a skip.
- Printers, Home Assistant, ntfy, Obico, and the identity issuer use recorded fixtures and fakes. They do not get containers.
- End-to-end tests stay few. Once the HTTP service exists, a test may perform one operation against the disposable Postgres. The user experience of the workshop screen is also part of that layer. Playwright drives a browser against the Compose sandbox. Mock Service Worker handlers describe the external APIs. The browser runs them as a service worker. The printer service calls the same handlers served as an HTTP server on that network. That suite is not built yet. Until it exists, a record or protocol change is not blocked for lack of a browser test, and the screen's decisions are the Bun unit tests.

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

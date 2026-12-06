# Test owned infrastructure for real and other protocols from fixtures

- Status: accepted
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

Which tests must exercise a real dependency, and which must not start one?

## Decision Drivers

- A migration or a query can be wrong in a way a mock will not reject.
- Printers, Home Assistant, ntfy, Obico, and the identity issuer are other people's protocols.
- GitHub-hosted runners can run Docker.
- A skipped integration test must not count as a pass.
- The suite should be wide at the integration layer, not a pyramid of mocks and not a browser farm.

## Considered Options

- A testing trophy: unit tests for pure decisions, integration tests for owned infrastructure, fixtures for external protocols, and a thin end-to-end layer
- A container for every dependency, including printers and Home Assistant
- Mocks for Postgres and object storage

## Decision Outcome

Chosen option: "A testing trophy: unit tests for pure decisions, integration tests for owned infrastructure, fixtures for external protocols, and a thin end-to-end layer", because the database is ours and the printers are not.

Postgres, and later object storage, run as disposable Testcontainers. `cargo test` starts them and fails when Docker is missing. External protocols use recorded fixtures and fakes. A few end-to-end tests may call the HTTP service against that disposable Postgres once the service exists. They do not drive a browser.

### Consequences

- Good, because a bad migration fails in CI against a real Postgres.
- Good, because printer tests do not require a fake printer appliance.
- Bad, because `cargo test` needs Docker once an integration test exists.
- Bad, because the first Postgres tests pay for a shared container harness instead of a one-off mock.

### Confirmation

Review uses [the testing guide](../development/testing.md#review). A pull request that mocks Postgres for a migration, skips an integration test because Docker is absent, or starts a container for a printer protocol does not pass.

## Pros and Cons of the Options

### A testing trophy

- Good, because each dependency is tested at the layer that can actually reject a mistake.
- Bad, because contributors need Docker for the integration tests.

### A container for every dependency

- Good, because every external service would have a live process in CI.
- Bad, because a fake Bambu printer or a fake identity issuer is another product to maintain.

### Mocks for Postgres and object storage

- Good, because the suite would not need Docker.
- Bad, because the mock can accept SQL or requests the real service rejects.

## More Information

Static checks stay in force: formatting, Clippy, and CodeQL when it can see Rust. Coverage upload is a later decision and is not required by this one.

The first use of the Postgres harness is the workshop-records issue. It does not build a container platform beyond that harness.

## Amendments

~~None.~~

### Amendment 1

- Date: 2026-12-06

This sentence is struck:

~~They do not drive a browser.~~

The thin end-to-end layer includes the user experience of the workshop screen. Those tests drive a browser with Playwright. They are not in the suite yet. Until that layer exists, a record or protocol change is not blocked because a browser test is missing. The Bun tests cover the screen's decisions in the meantime. Playwright does not replace the Postgres integration tests or the fixtures for external protocols.

### Amendment 2

- Date: 2026-12-06

The ephemeral end-to-end tests run the Compose sandbox, not the Testcontainers harness. Postgres and the printer service are the real processes. Playwright drives the browser against that sandbox.

An external protocol is mocked. A request the browser would send off this origin may be answered by a service worker. A request the printer service sends itself, including Moonraker and the identity issuer, is answered by a fake on the sandbox network. A service worker cannot see that request. The fake is not a product process, and `cargo test` still does not start a container for the protocol.

### Amendment 3

- Date: 2026-12-06

These sentences are struck:

~~A request the printer service sends itself, including Moonraker and the identity issuer, is answered by a fake on the sandbox network. A service worker cannot see that request.~~

Mock Service Worker handlers are the mock for an external HTTP API. In the browser those handlers run as a service worker and only see the page's requests. For Moonraker and the identity issuer, the same handlers are served as an HTTP server on the sandbox network, and the printer service calls that server. The in-browser worker still does not see the printer service's request. That server is not a product process, and `cargo test` still does not start a container for the protocol.

### Amendment 4

- Date: 2026-12-06

This sentence is struck:

~~They are not in the suite yet.~~

The behavioral scenarios are the Playwright tests in `e2e/`. They run against the Compose sandbox. A record or protocol change is still not blocked only because a browser scenario does not cover it yet.

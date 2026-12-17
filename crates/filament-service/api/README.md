# The public filament API's contract

`v1.yaml` is the OpenAPI document for `/api/filament/v1`, the public filament API ([ADR 0021](../../../docs/adr/0021-public-filament-api.md)). It is written by hand and is the contract: the service is built to match it, never the other way round.

`spectral.mjs` is the ruleset it is linted against, from the ADR's conventions:

- every operation names a scope, and describes 401, 403 and 404;
- errors are `application/problem+json`;
- every JSON request and answer body has an example, and Spectral checks each example against its schema; a label's PNG, SVG or PDF needs none;
- a list answers `items` and `next`, and takes `limit` and `cursor`;
- every property of an answer is required, so a missing value is `null`, never left out;
- a measured value is an amount with its unit, never a bare number;
- property and parameter names are snake_case.

The token endpoint follows OAuth (RFC 6749) rather than these conventions, and the ruleset leaves it out.

Run `bun run api:lint`. CI runs it on every pull request, and fails on any warning. `__tests__/spectral.test.ts` breaks the document one way per rule and checks that the rule says so; run it with `bun test crates/filament-service/api`.

## What it covers so far

The token endpoint, spools and their tags, places, moving a spool, usage reports, weighings, drying runs, the catalog and labels: every scope the ADR names. Until the service serves this document, its `info.version` stays `1.0.0-draft`, and nothing promises it to a client.

## Still to come

These are the ADR's other checks, which arrive with the service that meets the document:

- the service's tests check every request and answer against it, and a schema-driven fuzzer drives the running service;
- a client generated from it runs the ADR's scenarios against the real service;
- once `v1` is first published, each change is compared with it, and a breaking change fails the build.

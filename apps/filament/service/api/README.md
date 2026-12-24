# The public filament API's contract

`v1.yaml` is the OpenAPI document for `/api/filament/v1`, the public filament API ([ADR 0021](../../../../docs/adr/0021-public-filament-api.md)). It is written by hand and is the contract: the service is built to match it, never the other way round.

The Spoolman-compatible API's document, a separate contract, is in [`spoolman/`](spoolman/README.md).

`spectral.mjs` is the ruleset it is linted against, from the ADR's conventions:

- every operation names a scope, and describes 401, 403 and 404;
- errors are `application/problem+json`;
- every JSON request and answer body has an example, and Spectral checks each example against its schema; a label's PNG, SVG or PDF needs none;
- a list answers `items` and `next`, and takes `limit` and `cursor`;
- every property of an answer is required, so a missing value is `null`, never left out;
- a measured value is an amount with its unit, never a bare number;
- property and parameter names are snake_case.

The token endpoint follows OAuth (RFC 6749) rather than these conventions, and the ruleset leaves it out.

Run `bun run api:lint`. CI runs it on every pull request, and fails on any warning. `__tests__/spectral.test.ts` breaks the document one way per rule and checks that the rule says so; run it with `bun test apps/filament/service/api`.

## What it covers so far

The token endpoint, spools and their tags, places, moving a spool, usage reports, weighings, drying runs, the catalog and labels: every scope the ADR names. The service serves all of it, but `info.version` stays `1.0.0-draft` until `v1` is first published, and until then nothing promises it to a client.

## What the service serves so far

The token endpoint, the catalog's three reads, reading spools and places (`GET /spools`, `/spools/{code}`, `/places` and `/places/{place_code}`), adding a spool (`POST /spools`), editing one by JSON Merge Patch with `If-Match` (`PATCH /spools/{code}`), deleting one, with a `replacement` once prints or drying name it (`DELETE /spools/{code}`), a spool's actions: `used-up`, `in-stock`, `removed`, `restored`, adding and taking off tags, `move` and `return`, reporting usage (`POST /spools/{code}/usage`) and weighing (`POST /spools/{code}/weighings`), drying runs (`GET` and `POST /drying`, `GET` and `PATCH /drying/{run_id}`), and the spool, color and place labels (`/labels/…`). That is every operation in this document. Any other address under `/api/filament/v1` answers a `not-found` problem.

The service's tests check each answer they get from it against this document: `tests/support/contract.rs` finds the operation's response for the status and content type, and validates the body against its schema. An answer the document does not describe fails the test that got it, and so does a status it does not list for the operation. Each request body a test sends is checked against the operation's `requestBody` too, except one sent on purpose to be refused.

The PR compatibility gate compares both public v1 documents against the tested merge's first parent, including before the first published release. To run it locally with `oasdiff` 1.46.0 installed, run `python3 -m tools.ci.openapi_compatibility --base origin/main` from the repository root. Review changes to units and meaning even when the wire schema is unchanged.

## Still to come

The ADR also calls for:

- a schema-driven fuzzer drives the running service;
- a client generated from the document runs the ADR's scenarios against the real service.

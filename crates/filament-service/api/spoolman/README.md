# The Spoolman-compatible API's contract

`spoolman.yaml` is the OpenAPI document for `/spoolman/api/v1`, the Spoolman-compatible API ([ADR 0014](../../../../docs/adr/0014-spoolman-compatible-api.md)). Moonraker, OctoPrint-Spoolman and Home Assistant use it as if Prism3D were a Spoolman server. It is written by hand and is the contract: the service is built to match it, never the other way round. `info.version` stays `1.0.0-draft` until Milestone 1.

It follows Spoolman's REST API as of the release `info.x-spoolman-release` names, 0.27.1. That release's own document is pinned in `upstream/`, with Spoolman's MIT license. It came from Spoolman's published API docs, which its release workflow builds; nothing in Prism3D runs or depends on Spoolman.

## What holds it to Spoolman and to its clients

- `spectral.mjs` is the ruleset it is linted against, from the ADR's conventions:
  - every operation describes the allowlist's 403;
  - errors are Spoolman's `{"message": …}`, and a 422 is Spoolman's validation error;
  - every JSON request and answer body has an example, and Spectral checks each example against its schema;
  - an answer leaves a missing value out, as Spoolman does, rather than send `null`;
  - every `x-differs` says why, naming the ADR that decides it.
- `upstream.ts` compares each route the document serves with Spoolman's own document. A route, parameter, answer, property or value Spoolman does not have, an answer or property of Spoolman's the document leaves out, and a value Spoolman requires that the document does not, each fail, unless the document marks it `x-differs`. The document may be narrower than Spoolman: it may require more, or allow fewer values. A websocket is a `299` answer on its path, as Spoolman's own document describes them.
- `clients/` holds a contract for each client, written from its source at a pinned commit: the calls it makes, the bodies it sends, and the fields it reads. A field it `needs`, and fails without, must always be sent; one it only `reads` may be left out. `clients.ts` holds each contract against the document. The service's tests will drive the same calls against the service.

Run `bun run api:lint` and `bun test crates/filament-service/api`. CI runs both on every pull request.

## What it covers so far

The calls Moonraker and OctoPrint-Spoolman make: listing spools (`GET /spool`), reading one (`GET /spool/{spool_id}`), taking filament off one (`PUT /spool/{spool_id}/use`), and the spool websockets on `/spool` and `/spool/{spool_id}`. The service serves listing spools and reading one; taking filament off one and the websockets come next. It checks who may reach `/spoolman`: only an address on the allowlist Settings keeps, never a browser.

## Still to come

The rest of what ADR 0014 serves: `/info`, `/health`, adding, changing and deleting a spool, `measure`, tags, filaments and vendors, `/location`, `/field/spool`, `/setting/{key}` and the root websocket, with contracts for Home Assistant, Mainsail and Fluidd.

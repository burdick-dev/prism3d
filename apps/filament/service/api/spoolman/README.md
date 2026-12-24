# The Spoolman-compatible API's contract

`spoolman.yaml` is the OpenAPI document for `/spoolman/api/v1`, the Spoolman-compatible API ([ADR 0014](../../../../../docs/adr/0014-spoolman-compatible-api.md)). Moonraker, OctoPrint-Spoolman, Home Assistant, Mainsail and Fluidd use it as if Prism3D were a Spoolman server. It is written by hand and is the contract: the service is built to match it, never the other way round. `info.version` stays `1.0.0-draft` until Milestone 1.

It follows Spoolman's REST API as of the release `info.x-spoolman-release` names, 0.27.1. That release's own document is pinned in `upstream/`, with Spoolman's MIT license. It came from Spoolman's published API docs, which its release workflow builds; nothing in Prism3D runs or depends on Spoolman.

## What holds it to Spoolman and to its clients

- `spectral.mjs` is the ruleset it is linted against, from the ADR's conventions:
  - every operation describes the allowlist's 403;
  - every operation can succeed, unless it is marked `x-refused`: creating, changing or deleting a filament or vendor, which Prism3D always refuses;
  - errors are Spoolman's `{"message": …}`, and a 422 is Spoolman's validation error;
  - every JSON request and answer body has an example, and Spectral checks each example against its schema;
  - an answer leaves a missing value out, as Spoolman does, rather than send `null`;
  - every `x-differs` says why, naming the ADR that decides it.
- `upstream.ts` compares each route the document serves with Spoolman's own document. A route, parameter, answer, property or value Spoolman does not have, an answer or property of Spoolman's the document leaves out, and a value Spoolman requires that the document does not, each fail, unless the document marks it `x-differs`. The document may be narrower than Spoolman: it may require more, or allow fewer values. A websocket is a `299` answer on its path, as Spoolman's own document describes them.
- `clients/` holds a contract for each client, written from its source at a pinned commit: the calls it makes, the bodies it sends, and the fields it reads. A field it `needs`, and fails without, must always be sent; one it only `reads` may be left out. `clients.ts` holds each contract against the document; a concrete path such as `/setting/currency` reaches the template that names it. The `spoolman` integration suite sends these calls to the real service backed by disposable Postgres and checks the spool in the native API afterwards. It validates JSON request bodies against the operation before sending them (except intentionally malformed inputs), and validates real HTTP response statuses, content types, and bodies against the document.
- `python3 -m tools.ci.openapi_compatibility --base origin/main` compares both Prism3D Filament v1 contracts with the base revision using `oasdiff` 1.46.0. This protects existing Prism3D client contracts as well as the separate check against pinned upstream Spoolman. CI uses the tested merge's first parent as the base. Review still checks changes to units and behavior described in prose.

Run `bun run api:lint`, `bun test apps/filament/service/api`, and `cargo test --locked -p filament-service --test spoolman`.

## What it covers

Everything ADR 0014 serves, for Moonraker, OctoPrint-Spoolman, Home Assistant, Mainsail and Fluidd:

- spools: list, read, add, change, delete, `use`, `measure`, and linking and taking off tags;
- filaments and vendors: list and read; every change to one is refused;
- `/info`, `/health`, `/location`, `/field/{entity_type}` and `/setting/{key}`;
- the websockets on `/spool`, `/spool/{spool_id}`, `/filament`, `/filament/{filament_id}`, `/vendor`, `/vendor/{vendor_id}` and the root, `/`.

The service serves all of it, and admits only an address on the allowlist Settings keeps, never a browser. It does not serve `/backup`, `/export`, `/external`, `/search`, `/spool/group`, the field and location writes, or the tag scan relay for readers; each answers 404 in Spoolman's shape.

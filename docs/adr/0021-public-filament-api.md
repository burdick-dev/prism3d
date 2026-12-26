# Offer a versioned public filament API, and serve Spoolman's API over it

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-15

## Context and Problem Statement

The filament service's API (`/api/filament`) was built as the filament app's own backend. Several of its routes are shaped for one screen, such as `spools/untagged` and `places/order`, and it changes whenever the app does. [ADR 0014](0014-spoolman-compatible-api.md) plans a Spoolman-compatible API so Moonraker, OctoPrint and Home Assistant can use the spool library. Designing that API first would make Spoolman's shapes Prism3D's only public contract.

Scripts, scales, slicer plugins, dryers and other integrations need a contract that does not change under them: what can a client read and change in the spool library, how does it prove it may, and how is Spoolman compatibility kept without becoming the design?

## Decision Drivers

- A client builds against the contract and relies on it. Within a version it does not change.
- The filament service is the only writer of spools and places ([ADR 0010](0010-running-services.md)). A public API is another way in, not another writer.
- Spool codes are permanent and are what a person sees and a label carries. Spool numbers are internal ([ADR 0014](0014-spoolman-compatible-api.md)).
- People sign in with passkeys, or with an identity provider the deployment configures, and the app stores no passwords ([ADR 0004](0004-oidc-sign-in.md)). Those sign people in; they issue no tokens for another app's API.
- The web app is being regionalized. The API gets the same units a person can choose.
- Spoolman's clients cannot be changed and send no credentials.
- Apps share no database ([ADR 0007](0007-schema-migrations.md)), so what one app needs from another reaches it only through an API.

## Considered Options

- A public API at `/api/filament/v1`, separate from the app's own API, with Spoolman's API as a translation over it
- One API: `/api/filament` becomes public, and the app is its first client
- Spoolman's API as the only public API

## Decision Outcome

Chosen option: "A public API at `/api/filament/v1`, separate from the app's own API, with Spoolman's API as a translation over it", because the app's API can keep changing with its screens while the public contract changes only by version, and Spoolman compatibility is a view of Prism3D's operations rather than their design.

**Every app offers the others a contract:**
- Every [data owner](0010-running-services.md#storage-and-events) publishes a versioned contract. Filament's public HTTP API remains versioned below. Internal contracts are in-process Rust interfaces by default, not HTTP endpoints. [#535](https://github.com/prism3d-app/prism3d/issues/535) defines the cross-owner contracts for committed records, identity, device observations, managed objects and commands.
- The [Observations contract](0013-sampled-readings.md#recording-and-reading-observations) separates measurement submission, authorized history queries and ordered recovery. Reading a series grants no authority to operate its device.
- The [Machines contract](0010-running-services.md#machines-and-capabilities) identifies the physical machine separately from the requested process. A job outcome identifies the machine and job without requiring FDM fields. Filament usage is an FDM fact, not a required part of every job outcome.
- A contract covers queries, commands and notifications. Modules call it in process. Publishing a contract does not automatically expose an HTTP endpoint. A future network adapter must preserve the same semantics. [#535](0010-running-services.md#what-535-537-and-569-implement) replaces today's cross-app writes with operations on the owning module. A notification alone cannot replace a transactional check.
- Each contract follows the conventions, versions and contract tests below, unless #535 records a reason for a difference. Routes shaped for one screen stay private to their app.
- An app's contract is the same whether its code runs in a program of its own or inside another, and whether that app is bundled or alone.
- How one app proves to another that it may call, and which scopes it holds, is #535's to decide. A contract that crosses between apps never relies on reaching the other app's database.

**Two APIs over one service:**
- The public API is `/api/filament/v1`. The app's API stays at `/api/filament`, may change with the app, and is promised to no one.
- Both call the same filament-service code. An operation exists once; each API is a way to reach it.
- `/spoolman` (ADR 0014) is a translation over the public API's operations. Anything it can do, the public API can do. It adds no behaviour of its own.

**Who may call it:**
- The filament service issues the API's tokens itself: it is a small OAuth authorization server for this API, whichever provider people sign in with, bundled or on its own.
- Only an Admin can register, list or revoke clients, and only when human authentication is required. A [Home Assistant App](0004-oidc-sign-in.md#home-assistant-apps) requires authentication at ingress and is not an open workshop. Settings → Filament takes a name, such as "Home Assistant", and the scopes the client may have. The client's secret is shown once and stored hashed.
- A client belongs to the workshop, not to the person who registered it. It records no profile, anyone who can change settings can revoke it, and removing a profile ([ADR 0004](0004-oidc-sign-in.md)) leaves every client working.
- Where a deployment runs without sign-in ([ADR 0004](0004-oidc-sign-in.md)), the public API is not available: there is no Developers page, no client can be registered or listed in settings, and every request to `/api/filament/v1`, the token endpoint included, is refused. Clients registered before keep their registrations and work again once sign-in is back.
- A client gets a short-lived access token from `POST /api/filament/v1/token` with the OAuth client-credentials grant, and sends it in `Authorization: Bearer`. A token in a URL is refused.
- The token request and every request carrying a token travel over HTTPS as far as the deployment's proxy or ingress. The bundled proxy speaks plain HTTP, so a deployment that serves the API beyond its own host puts TLS in front of it, as the cluster's ingress does. From the proxy to the filament service the request is plain HTTP on the deployment's internal network, where the filament service's port is not published ([ADR 0015](0015-filament-service-process.md)).
- The token's scopes say what the client may do. Each area has its own read and write scope:

  | Scope | Allows |
  |---|---|
  | `spools:read`, `spools:write` | spools and their tags: add, edit purchase and filament, mark used up and restore, remove a used-up spool and bring it back, delete a mistake, add and remove tags |
  | `places:read`, `places:write` | places and their spots; moving a spool and returning it home |
  | `condition:read`, `condition:write` | what is observed about a spool: filament used, weighings, drying runs |
  | `catalog:read` | the published catalog's filaments and colors, and how many of each you own |
  | `labels:read` | spool, color and place labels as PNG, SVG or PDF |

- Marking a spool used up is `spools:write`: it is a person's judgement, not an observation. Bringing a used-up spool back records the weight it has left, so it needs `condition:write` as well.
- Deleting a mistake removes a spool for good. A spool with nothing recorded is simply deleted.
- A spool with a print or a drying run recorded can be deleted only by naming a replacement spool, through this API and the app alike. Its prints, drying runs and tags all move to the replacement. Because that changes the replacement's history and may take grams off it, the request needs `condition:write` as well as `spools:write`. The request says whether the grams its prints took off are taken off the replacement too. The app's delete dialog shows what moves, such as "3 prints, 140 g", and a "Take the 140 g off R4T9X too" checkbox, ticked by default. A delete without a replacement is refused with 409.
- A print is never removed with its spool, so a print already charged cannot be charged again to whichever spool is in that spot later. A moved print keeps the weights it was charged from, and the replacement keeps what was actually taken off it: the moved grams, or nothing if the request did not ask. A later correction to that print changes the replacement only by the difference from what was taken off it, never by a figure worked out from the replacement's own starting weight.
- A used-up spool can be removed, so it no longer clutters the app. A removed spool leaves My spools, Used up, search and every spool picker. A print and a printer's history still name it and link to its page, which opens with a "Removed" note and a Restore button. Restoring brings it back as used up. Through this API, lists leave removed spools out unless asked with `?removed=true`, and reading one by its code still works. Only a used-up spool can be removed.
- Every operation needs a client's token. The token endpoint is the exception: it takes the client's id and secret instead, and refuses wrong or revoked ones.
- The [browser change stream](0020-server-data-and-change-stream.md) is not part of the public API. Internal subscriptions do not require exposing it. If external subscriptions are added, clients may only receive events for areas they can read.
- An MCP server for assistants is not part of this decision. If one is built, it calls this API with the same scopes, authorized by the same authorization server.

**Identifiers:**
- A spool is its code: `/api/filament/v1/spools/K7Q2M`.
- A place gets a code too: three characters from the spool codes' alphabet (capitals and digits without 0, O, 1, I and L), such as `R7K`. The length alone tells a place code from a spool code. A place code is never given to another place, a deleted place's included. A place's label, page address, API path and the app's own API name a place only by its code; the place's database id never leaves the service.
- A catalog filament or color is the catalog's own id.
- Anything else with no code, such as a drying run, is its UUID. Internal keys stay UUIDv4.

**Conventions:**
- Errors are `application/problem+json` ([RFC 9457](https://www.rfc-editor.org/rfc/rfc9457)), with `errors` for each field on a 422.
- A list answers `{"items": [...], "next": "<cursor>"}` and takes `limit` and `cursor`. There are no page numbers.
- Filters are query parameters named after fields. There is no query language.
- A value that can be missing is sent as `null`, never left out. Every property is always present.
- Times are RFC 3339 in UTC. A date without a time, such as a purchase date, is `YYYY-MM-DD`.
- Edits are `PATCH` with JSON Merge Patch ([RFC 7396](https://www.rfc-editor.org/rfc/rfc7396)). An action with its own meaning is a `POST` to it, such as `/spools/{code}/usage`, `/weighings`, `/move` or `/used-up`.
- Each resource carries an `ETag`. A `PATCH` may send `If-Match`, and a resource changed since then answers 412.
- Names are snake_case.

**Amounts:**
- Every amount is an object with its unit, in requests and answers: `{"value": 812.4, "unit": "g"}`. That covers weights, lengths, temperatures, durations and density.
- The units are: weight `g`, `kg`, `oz`, `lb`; length `mm`, `m`, `ft`; temperature `C`, `F`; duration `min`, `h`; density `g/cm3` only.
- A request may send any of them. Prism3D converts.
- A client may ask for its units for each kind of quantity, such as `?units=weight:oz,temperature:F`. Anything it does not name, and every answer when it names none, is in `g`, `mm`, `C`, `min` and `g/cm3`. That default is fixed for the version; it is not a workshop setting. What regional settings mean for this API is looked at again when Prism3D is localized.

**A spool** is grouped the way its page is:
- `code`, and `state`: `in_stock` or `used_up`.
- `filament`: its catalog color (or `null` for a custom spool), brand, name, material, color with a list of hex values, diameter, density, nozzle and bed temperature ranges, and `edited`, the values a person changed over the catalog's.
- `amount`: `starting`, `remaining` and `empty_spool`. Used is starting less remaining and is not sent.
- `place` and `home`: each a place's code and name with its spot, or `null`.
- `purchase`: `price`, `seller`, `order_number`, `purchase_date`, `lot` and `purchased_as`.
- `tags`, `last_drying` (its id, start, duration, temperature and place, or `null`), `notes`, `created_at` and `updated_at`.

**Usage:**
- A usage report carries an amount, by weight or by length, and optionally the print it belongs to and a report id.
- A print is the client's id for it, its name, its printer and its outcome. Reports from one client with the same print id add up to one entry in the spool's Recent prints, so a client can report as it goes and end with the outcome.
- Print ids and report ids belong to the client that sends them: they are scoped to its registration, so two clients may use the same ids without their prints merging or their reports being taken for each other's.
- A report from the same client repeating a report id, for the same spool with the same amount and print, is answered as the first was and is not counted again. The same report id with a different spool, amount or print answers 409 and changes nothing.
- A length is converted to grams with the spool's diameter and density. The remaining weight never goes below zero.

**Versions:**
- `v1` stays compatible: fields and endpoints may be added. Removing or renaming anything, adding a required input, narrowing a type, or changing a unit or a meaning makes `v2`.

**The contract:**
- The OpenAPI document for `v1` is written by hand, not generated from the code. It is the contract, and it lives in the repository with each release.
- It is served only from the Developers page, to whoever may open that page. It is not served at an address of its own.

**Testing the contract:**
- The provider's tests check every request and answer against the document, and a schema-driven fuzzer drives the running service from it.
- The document is linted against a ruleset written from these conventions: problem errors, cursor lists, amount objects, every property present, snake_case, a scope, examples and error answers on every operation. A document that breaks them fails the build.
- Every example in the document is validated against its schema.
- Each change is compared with the last published `v1`. A breaking change, as listed under Versions, fails the build.
- A client generated only from the document runs scenarios against the real service: add a spool, move it, report usage with a report id, weigh it, mark it used up. A task that needs knowledge of the code means the document is incomplete.
- For Spoolman, see [ADR 0014](0014-spoolman-compatible-api.md).

**The Developers page:**
- Each person can turn on "Show developer tools" in their own settings, kept with their profile ([ADR 0004](0004-oidc-sign-in.md)). The filament service stores the setting.
- With it on, the filament app shows a Developers page: the API reference drawn from the document, the document to download, the scopes, and how to point a Spoolman client at `/spoolman` (the server address, and where a spool's Spoolman id is shown). It links to settings for registering clients and for the allowlist; it changes neither.
- API clients and the `/spoolman` allowlist are Admin settings, independent of the developer tools preference. The allowlist remains available in open mode. Never allowlist the Supervisor as a substitute for identifying the actual Spoolman client.

### Consequences

- Good, because integrations get a contract that does not change under them, and the app keeps changing freely.
- Good, because a scale or printer integration can be granted `condition:write` and can never rename or delete a spool.
- Good, because Spoolman's clients and Prism3D's own clients reach the same operations, so a spool reads the same whichever way it changed.
- Good, because a usage report retried with its report id does not take grams off a real spool twice. A report sent without an id is counted each time it arrives, so a client that retries sends one.
- Good, because the document is checked for soundness and compatibility, not only for being met.
- Good, because a spool added by mistake can be deleted without losing what its prints used, and an old used-up spool can be hidden without leaving a print naming a spool nobody can find.
- Bad, because two route sets reach the same operations, and both have to be kept right.
- Bad, because the filament service keeps client registrations and issues tokens: an authorization server to keep secure.
- Bad, because amount objects are more to read for a client than a number with its unit in the name.
- Bad, because places need codes, and every place reference in the app's API moves from an id to a code.

### Confirmation

- `/api/filament/v1` and `/api/filament` call the same operations. Review rejects a public route that writes through code of its own.
- Every request is refused while the deployment runs without sign-in. A token request with a wrong or revoked client id or secret is refused. Any other request without a valid token, with a token in the URL, with a revoked client's token, or with a scope that does not allow it is refused.
- The build fails on a lint error, an invalid example, a breaking change from the last published `v1`, or an answer that does not match the document.
- No property is ever left out of an answer.
- A usage report sent twice by one client with one report id takes its grams off once; a second client's report with the same id is counted on its own; a report id reused for a different report answers 409.
- Deleting a spool that has a print or a drying run recorded is refused without a replacement, and refused to a client without `condition:write`. With one, every print, drying run and tag names the replacement afterwards, the replacement loses the grams only when the request asked for it, and no print is removed.
- A correction to a moved print changes the replacement by the difference from what was taken off it. A printer's usage being worked out while a spool is deleted is applied to the replacement, or worked out again, never recorded as handled without being applied: the delete and usage accounting take the same lock.
- Bringing a used-up spool back is refused to a client without `condition:write`.
- A removed spool is left out of every list unless asked for, still opens by its code, and comes back as used up when restored. Removing a spool that is not used up is refused.

## Pros and Cons of the Options

### A public API at `/api/filament/v1`, separate from the app's own API

- Good, because the public contract changes only by version while the app changes with its screens.
- Good, because screen-shaped reads stay private.
- Bad, because there are two route sets over one set of operations.

### One API: `/api/filament` becomes public

- Good, because one set of endpoints is kept right, and the app proves it.
- Bad, because every app change becomes a public API change to keep compatible.

### Spoolman's API as the only public API

- Good, because existing clients would already speak it.
- Bad, because integer ids, a flat spool, a free-text location and no units would become Prism3D's contract.
- Bad, because there would be no scopes, no report ids and no place for what Spoolman lacks, such as drying runs.

## More Information

- [ADR 0014](0014-spoolman-compatible-api.md) is the Spoolman translation over this API.
- [ADR 0022](0022-filament-product.md) makes the filament app a product of its own; this API is the same bundled or standalone.
- [ADR 0004](0004-oidc-sign-in.md) is sign-in. [ADR 0011](0011-settings.md) puts each setting in the service that acts on it.
- #123 step 6 becomes this API, then Spoolman over it.
- Look at this again when Prism3D is localized or external clients need a change stream.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.

# Serve a Spoolman-compatible API from the filament service

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-11

## Context and Problem Statement

Moonraker, OctoPrint-Spoolman, Home Assistant and similar tools keep spool usage in [Spoolman](https://github.com/Donkie/Spoolman). Prism3D keeps its own spool library in the filament service (ADR 0010). The goal (#123) is that these tools can use Prism3D's spool library as if it were Spoolman, without a Spoolman server alongside it.

Spoolman has no sign-in, and these clients send no credentials. Its ids are integers, while Prism3D's are UUIDs. Where does the API live, who may call it, and how do Prism3D's spools appear in it?

## Decision Drivers

- The filament service is the only writer of places and spools (ADR 0010).
- Unchanged clients must work. Moonraker takes a server URL and adds `/api`. It reports usage only while its websocket to `/api/v1/spool` is open.
- People sign in to the web app (ADR 0004). These clients can't.
- The catalog is the published filament catalog ([ADR 0018](0018-published-filament-catalog.md), [ADR 0016](0016-merged-filament-catalog.md)). It is published and read-only to Prism3D.
- A spool can be identified by its QR label, an NFC tag, or a Bambu RFID tray UUID (#123).

## Considered Options

- Serve a Spoolman-compatible API from the filament service at `/spoolman`, limited by a client-IP allowlist
- The same API, with a token for each integration in the path
- The same API, behind the web app's sign-in
- Run a real Spoolman and sync Prism3D's spools into it

## Decision Outcome

Chosen option: "Serve a Spoolman-compatible API from the filament service at `/spoolman`, limited by a client-IP allowlist", because unchanged clients can use it, and Prism3D keeps one spool library with one writer. [FilaMan's Spoolman API plugin](https://github.com/Fire-Devils/filaman-spoolmanapi-plugin) takes the same approach.

**Where it lives:**
- The filament service serves Spoolman's `/api/v1` routes and websockets under `/spoolman` on the workshop origin (ADR 0008).
- A client's server URL is `https://<prism3d>/spoolman`.
- `/spoolman` is a translation over the public filament API's operations ([ADR 0021](0021-public-filament-api.md)). It adds no behaviour of its own, and anything it can do, the public API can do. The Spoolman shape is a view over the same rows, never a second store.

**Who may call it:**
- `/spoolman` does not use the web app's sign-in.
- Every request and websocket is checked against a client-IP allowlist. The list holds addresses and CIDR ranges.
- The filament service stores the allowlist as its own setting (ADR 0011). It starts empty, so nothing can reach `/spoolman` until someone adds an address.
- The allowlist uses the client address reported by the ingress, followed back through the proxies Settings trusts ([ADR 0025](0025-trusted-proxies-and-tailscale.md)), and trusts no other forwarding header.
- The setup guide names the addresses of the printers and of Home Assistant, not a whole network.
- `/spoolman` serves no browser. It sends no CORS headers, and it refuses any request or websocket upgrade that carries an `Origin` header, which browsers send and Moonraker, OctoPrint-Spoolman and Home Assistant do not. Otherwise a page from another site, open in a browser whose address is on the allowlist, could read spool events, since a websocket is not subject to CORS, or send a change, since a form post needs no CORS answer. Fluidd opens its live spool websocket from the browser rather than from Moonraker, so Fluidd lists spools through Moonraker's proxy but gets no live updates.

**How Prism3D's records appear:**
- A Spoolman **vendor** is a brand, as the spools' own values name it.
- A Spoolman **filament** is a filament and color in one size, as the spools' own values describe it. It carries density, diameter, net weight, empty spool weight, color and temperatures from the spools' copies of the catalog, with the values edited on them.
- There are no separate own vendors or filaments. A custom spool is one with no catalog link and its own copy; a linked spool whose color the loaded catalog lacks keeps its link and its copy (ADR 0018). The catalog is never changed through `/spoolman`.
- A Spoolman **spool** is a spool. Its `location` is the name of its place, and its archived state is a spool that is used up.
- The Spoolman id must be an integer: Moonraker, OctoPrint-Spoolman and Home Assistant all convert it to one. A spool's id is its `spools.number`, which is never reused. Filaments and vendors get numbers of their own, kept in a table. A vendor is keyed by its brand. A filament is keyed by its catalog color, or by having none for custom spools, and by every value it shows, as each spool's copy and edits make them: brand, name, material, color, diameter, density, net weight, empty spool weight and temperatures. Spools whose values all match share a filament; a spool with an edited density, or any other value of its own, gets a filament of its own. An edit that changes a spool's values moves it to the filament with those values.
- People never see a spool's number in the app, with one exception: while the allowlist holds at least one address, the spool page's Purchase details shows "Spoolman id 57", for a slicer profile or a Klipper macro such as `SET_ACTIVE_SPOOL ID=57`. A spool's label, its page's address and every list show its code, five random letters and digits such as `K7Q2M`. A code always has a letter, so an address of only digits is an old number, and a deleted spool's code is never given to another spool.
- A spool keeps its starting weight, so the used weight can be reported.
- Answers follow Spoolman: a missing value is left out, times end in `Z`, a color is hex without `#`, and each `extra` value is a JSON-encoded string. A spool's `extra` carries its code as `code`, which Home Assistant shows; Mainsail and Fluidd do not show `extra`, and tell spools of one filament apart by remaining weight and location, as with Spoolman.

**Usage and weights:**
- `use` with `use_weight` subtracts grams.
- `use` with `use_length` converts millimeters to grams using the filament's density and diameter.
- `measure` takes the gross weight and subtracts the empty spool weight.
- Each of these is the public API's usage report or weighing, with no print and no report id, so it reaches the spool through the same path as a filament-used event from the printer service.
- The remaining weight never goes below zero.
- `use` answers quickly: OctoPrint-Spoolman gives up after one second and sends it again, and Spoolman's requests carry nothing that would let a repeat be recognized.
- A printer whose filament use Prism3D records from its own jobs never also reports through `/spoolman`. Its Moonraker `[spoolman]` section stays off. Prism3D records the Snapmaker U1's use itself, for each of its feed channels, because Moonraker charges every extruder to a single active spool. On such a printer, Mainsail and Fluidd show no spools, since Moonraker's Spoolman proxy works only while its `[spoolman]` section is on; its spools are shown in Prism3D.

**Changes through `/spoolman`:**
- `PATCH /spool/{id}` accepts `location`, which must name one of your places and moves the spool as a person would, and `remaining_weight` and `used_weight`, recorded as a weighing. It also accepts `initial_weight`, `spool_weight`, `price`, `lot_nr` and `comment`, as the same edits a person makes, and `archived`, which marks the spool used up or restores it.
- It refuses `filament_id`, because linking a spool to another filament is confirmed value by value in the app (#212), and `first_used` and `last_used`, which Prism3D sets from usage. A refused key or an unknown place answers 400 with a `message`.
- `POST /spool` adds a spool of an existing filament id: linked to that filament's catalog color, or a copy of its custom details. An unknown filament id answers 400.
- Creating, changing or deleting a vendor or a filament is refused.
- Deleting a spool follows the public API's rule for deleting a mistake. Spoolman has no way to name a replacement, so deleting a spool with a print or a drying run recorded is refused.
- A removed spool ([ADR 0021](0021-public-filament-api.md)) is left out of every list, with `allow_archived` too, and still reads by its id.

**Tags:**
- A spool can have any number of tags. A tag is a UID with an optional format: a QR code, an NFC tag, or a Bambu RFID tray UUID.
- Where the Spoolman release followed has tag endpoints (`/spool/{id}/tag`), they read and write the same tags the app shows.
- The filament service links a Bambu tray UUID that the printer service reports (#12).

**Change feed:**
- The websockets at `/api/v1/`, `/api/v1/spool`, `/api/v1/spool/{id}`, and those for filaments and vendors, send `added`, `updated` and `deleted` events in Spoolman's shape for every change the filament service makes, whatever caused it. The filament service drives them from its own change listener; they do not make the app's change stream ([ADR 0020](0020-server-data-and-change-stream.md)) part of the public API. They answer pings, and answer any text with `{"status":"healthy"}`.
- Moonraker reports usage only while its websocket to `/api/v1/spool` is open.

**What is served:**
- `/info`, and `/health` answering `{"status":"healthy"}`.
- Spools: list (archived left out unless `allow_archived` is true, in either spelling, `true` or `True`), read, add, change, delete, `use` and `measure`.
- Filaments and vendors: list and read.
- `/location`, `/field/spool` and `/setting/{key}`. A setting Prism3D does not have, such as `currency`, answers as not set.
- The websockets above.

**Not served:** `/backup`, `/export`, the SpoolmanDB lookup (`/external`), and the tag-scan relay for readers.

### Consequences

- Good, because Moonraker, OctoPrint and Home Assistant work against Prism3D without a Spoolman server.
- Good, because there is still one spool library and one writer.
- Good, because a spool reads the same whether it was used up from Klipper, from a Bambu AMS, or from the app.
- Bad, because `/spoolman` is open to any address on the allowlist with no further check, as Spoolman itself is.
- Bad, because Prism3D follows Spoolman's API as clients use it, and a Spoolman release can change it.
- Bad, because the records need integer numbers alongside their UUIDs.
- Bad, because Fluidd's live spool updates do not work.
- Bad, because a `use` that was applied but whose answer was lost or came after OctoPrint-Spoolman's one second is sent again and taken off a second time. Answering quickly narrows this; nothing in Spoolman's requests lets Prism3D tell the repeat apart. A client that needs exactly-once usage uses the public API's report ids instead.

### Confirmation

- Only the filament service serves `/spoolman`, and it writes through the same code as the public API.
- A request or websocket from an address that is not on the allowlist is refused, and so is any request or websocket upgrade with an `Origin` header. An empty allowlist refuses every request.
- Tests drive the API with contracts written for each client from its source and recorded requests: Moonraker, OctoPrint-Spoolman, Home Assistant, Mainsail and Fluidd. Each contract lists the calls the client makes and the fields it reads, and the tests check the spool in the public API afterwards (ADR 0005).
- `/spoolman`'s description of each route it serves is compared with Spoolman's own OpenAPI for the release followed. Every difference is one this record lists, such as a refused change or the absent CORS headers.
- Review rejects a second spool store, Spoolman as a dependency, a token in the path, the web app's sign-in on `/spoolman`, and a printer charged both from its jobs and through `/spoolman`.

## Pros and Cons of the Options

### Serve a Spoolman-compatible API from the filament service at `/spoolman`, limited by a client-IP allowlist

- Good, because unchanged clients work, and the server URL is all a person sets.
- Good, because FilaMan runs the same shape with these clients.
- Bad, because an address on the allowlist is trusted completely.

### The same API, with a token for each integration in the path

- Good, because each integration can be revoked on its own.
- Bad, because the token sits in a URL that clients log and show.
- Bad, because no other Spoolman-compatible server does this, so guides and client defaults don't match.

### The same API, behind the web app's sign-in

- Good, because there would be only one way in.
- Bad, because Moonraker, OctoPrint and Home Assistant can't sign in, so none of them would work.

### Run a real Spoolman and sync Prism3D's spools into it

- Good, because the API is Spoolman's own.
- Bad, because it is another service and database to run (ADR 0006), with two writers of the same spool.
- Bad, because syncing usage both ways can lose or double-count grams.

## More Information

- #123 sets out the filament app and this API. #10, #11 and #12 are its parts.
- ADR 0004, ADR 0008, ADR 0010 and ADR 0011 set sign-in, the origin, the filament service and its settings.
- The routes and payloads follow Spoolman 0.27.1. Moonraker's `spoolman` component, OctoPrint-Spoolman's connector, the Home Assistant integration, and Mainsail's and Fluidd's Spoolman code were read on 2026-12-15 to find the calls they make and the fields they read.
- [ADR 0021](0021-public-filament-api.md) is the public API this translates.
- Look at this again if a client needs a route outside the scope above, or if Spoolman adds sign-in.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.

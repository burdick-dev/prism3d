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
- The web app signs in through OIDC (ADR 0004). These clients can't.
- The catalogue is the Open Filament Database snapshot, not SpoolmanDB.
- A spool can be identified by its QR label, an NFC tag, or a Bambu RFID tray UUID (#123).

## Considered Options

- Serve a Spoolman-compatible API from the filament service at `/spoolman`, limited by a client-IP allowlist
- The same API, with a token for each integration in the path
- The same API, behind OIDC sign-in
- Run a real Spoolman and sync Prism3D's spools into it

## Decision Outcome

Chosen option: "Serve a Spoolman-compatible API from the filament service at `/spoolman`, limited by a client-IP allowlist", because unchanged clients can use it, and Prism3D keeps one spool library with one writer. [FilaMan's Spoolman API plugin](https://github.com/Fire-Devils/filaman-spoolmanapi-plugin) takes the same approach.

**Where it lives:**
- The filament service serves Spoolman's `/api/v1` routes and websockets under `/spoolman` on the workshop origin (ADR 0008).
- A client's server URL is `https://<prism3d>/spoolman`.
- Prism3D's own filament API stays separate. The Spoolman shape is a view over the same rows, never a second store.

**Who may call it:**
- `/spoolman` does not use OIDC sign-in.
- Every request and websocket is checked against a client-IP allowlist. The list holds addresses and CIDR ranges.
- The filament service stores the allowlist as its own setting (ADR 0011). It starts empty, so nothing can reach `/spoolman` until someone adds an address.
- The allowlist uses the client address reported by the ingress, and trusts no other forwarding header.

**How Prism3D's records appear:**
- A Spoolman **vendor** is an Open Filament Database brand, or one a person adds.
- A Spoolman **filament** is a catalogue colour in one size, or one a person adds. It carries density, diameter, net weight, empty spool weight, colour and temperatures from the catalogue.
- A Spoolman **spool** is a spool. Its `location` is the name of its place, and its archived state is a spool that is used up.
- Spools, filaments and vendors each get a short integer number. That number is the Spoolman id, and the spool's number is the one printed on its label. A number is never reused.
- A spool keeps its starting weight, so the used weight can be reported.
- Spoolman's `extra` fields are kept for each record as Spoolman expects. They carry nothing Prism3D reads.

**Usage and weights:**
- `use` with `use_weight` subtracts grams.
- `use` with `use_length` converts millimetres to grams using the filament's density and diameter.
- `measure` takes the gross weight and subtracts the empty spool weight.
- Each of these changes the spool through the same filament-service path as a filament-used event from the printer service.
- The remaining weight never goes below zero.

**Tags:**
- A spool can have any number of tags. A tag is a UID with an optional format: a QR code, an NFC tag, or a Bambu RFID tray UUID.
- The tag endpoints (`/spool/{id}/tag`) read and write the same tags the app shows.
- The filament service links a Bambu tray UUID that the printer service reports (#12).

**Change feed:**
- The websockets send `added`, `updated` and `deleted` events in Spoolman's shape for every change the filament service makes, whatever caused it.

**Scope:**
1. **First:** `/info`, `/health`, listing and reading spools, `use`, `measure`, and the spool websockets. This is what Moonraker and OctoPrint call.
2. **Then:**
   - creating, changing and deleting vendors, filaments and spools;
   - `/location`, `/material`, `/field` and `/setting`;
   - tags;
   - the vendor and filament websockets.

   This is what Mainsail, Fluidd and Home Assistant use.

**Not served:** `/backup`, `/export`, the SpoolmanDB lookup (`/external`), and the tag-scan relay for readers.

### Consequences

- Good, because Moonraker, OctoPrint and Home Assistant work against Prism3D without a Spoolman server.
- Good, because there is still one spool library and one writer.
- Good, because a spool reads the same whether it was used up from Klipper, from a Bambu AMS, or from the app.
- Bad, because `/spoolman` is open to any address on the allowlist with no further check, as Spoolman itself is.
- Bad, because Prism3D follows Spoolman's API as clients use it, and a Spoolman release can change it.
- Bad, because the records need integer numbers alongside their UUIDs.

### Confirmation

- Only the filament service serves `/spoolman`, and it writes through the same code as its own API.
- A request or websocket from an address that is not on the allowlist is refused. An empty allowlist refuses every request.
- Tests drive the API with the calls Moonraker and OctoPrint make, from recorded requests, and check the spool in Prism3D's own API afterwards (ADR 0005).
- Review rejects a second spool store, Spoolman as a dependency, a token in the path, and OIDC on `/spoolman`.

## Pros and Cons of the Options

### Serve a Spoolman-compatible API from the filament service at `/spoolman`, limited by a client-IP allowlist

- Good, because unchanged clients work, and the server URL is all a person sets.
- Good, because FilaMan runs the same shape with these clients.
- Bad, because an address on the allowlist is trusted completely.

### The same API, with a token for each integration in the path

- Good, because each integration can be revoked on its own.
- Bad, because the token sits in a URL that clients log and show.
- Bad, because no other Spoolman-compatible server does this, so guides and client defaults don't match.

### The same API, behind OIDC sign-in

- Good, because there would be only one way in.
- Bad, because Moonraker, OctoPrint and Home Assistant can't sign in, so none of them would work.

### Run a real Spoolman and sync Prism3D's spools into it

- Good, because the API is Spoolman's own.
- Bad, because it is another service and database to run (ADR 0006), with two writers of the same spool.
- Bad, because syncing usage both ways can lose or double-count grams.

## More Information

- #123 sets out the filament app and this API. #10, #11 and #12 are its parts.
- ADR 0004, ADR 0008, ADR 0010 and ADR 0011 set sign-in, the origin, the filament service and its settings.
- The routes and payloads follow Spoolman 0.27.1. Moonraker's `spoolman` component and OctoPrint-Spoolman's connector were read to find the calls they make.
- Look at this again if a client needs a route outside the scope above, or if Spoolman adds sign-in.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

~~None.~~

### Amendment 1

- Date: 2026-12-11

This sentence is struck:

~~The catalogue is the Open Filament Database snapshot, not SpoolmanDB.~~

The catalog is the merged filament catalog (ADR 0016): the Open Filament Database, with what OpenPrintTag, SpoolmanDB and FilamentColors.xyz add to it. SpoolmanDB is one of its sources, not the catalog itself (#123).

### Amendment 2

- Date: 2026-12-11

This sentence of Amendment 1 is struck:

~~The catalog is the merged filament catalog (ADR 0016): the Open Filament Database, with what OpenPrintTag, SpoolmanDB and FilamentColors.xyz add to it. SpoolmanDB is one of its sources, not the catalog itself (#123).~~

The catalog is the merged filament catalog (ADR 0016): the Open Filament Database, with what OpenPrintTag and FilamentColors.xyz add to it and makers' data sheets over them. SpoolmanDB is not one of its sources ([ADR 0016 Amendment 1](0016-merged-filament-catalog.md#amendment-1), #144).

### Amendment 3

- Date: 2026-12-11

The catalog is published and read-only to Prism3D ([ADR 0018](0018-published-filament-catalog.md)). A vendor or filament a person adds is their own, and never part of the catalog.

These sentences are struck:

~~The catalog is the merged filament catalog (ADR 0016): the Open Filament Database, with what OpenPrintTag and FilamentColors.xyz add to it and makers' data sheets over them. SpoolmanDB is not one of its sources ([ADR 0016 Amendment 1](0016-merged-filament-catalog.md#amendment-1), #144).~~

~~- A Spoolman **vendor** is an Open Filament Database brand, or one a person adds.~~

~~- A Spoolman **filament** is a catalogue colour in one size, or one a person adds. It carries density, diameter, net weight, empty spool weight, colour and temperatures from the catalogue.~~

They are replaced by:

The catalog is the published filament catalog (ADR 0018), merged as ADR 0016 sets out.

- A Spoolman **vendor** is a catalog brand, or one a person adds.
- A Spoolman **filament** is a catalog color in one size, or one a person adds. A catalog one carries density, diameter, net weight, empty spool weight, color and temperatures from the catalog.
- Creating a vendor or filament creates the person's own. Changing or deleting a catalog vendor or filament is refused; the person's own can be changed, and deleted while no spool uses it.

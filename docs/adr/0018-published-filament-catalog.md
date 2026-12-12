# Build the filament catalog apart from Prism3D and publish it for Prism3D to read

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-11

## Context and Problem Statement

Prism3D merges the Open Filament Database (OFDB), OpenPrintTag, FilamentColors.xyz and makers' data sheets when the filament service starts (ADR 0016). The catalogs are baked into the image, so a catalog is only as new as the image. Makers' data sheets are already scraped and checked in a separate repository, burdick-dev/filament-datasheets.

The catalog should say more than any one source does: what each maker sells now, what is out of stock, what has been discontinued, and which revision of a product a spool is. 3D Filament Profiles lists 1,252 brands and 38,487 filaments; OFDB has 186 brands and 16,264 colors. A catalog that size, with sheets, results and history, is too large to bake into every image and too slow-moving to refresh only with new images.

A person must be able to record a spool of a filament the catalog lacks, but must not be able to change the catalog.

Where is the catalog built, how does it reach Prism3D, and how do a person's own filaments stay apart from it?

## Decision Drivers

- The catalog is one thing, built in one place, and every Prism3D reads the same one.
- A source dropping an entry does not drop it from the catalog. A spool's catalog id never stops resolving.
- Stock and discontinued states are only useful while current.
- Prism3D keeps working without a network.
- Prism3D searches the catalog only to match a spool to a known filament. It shows everything known about that filament.
- A person's own filaments are never shown as catalog entries.
- Every value names its source, and only openly licensed sources are used (ADR 0016).

## Considered Options

- Build the catalog in its own repository, publish it as static files, and have Prism3D read them while running
- Keep merging in Prism3D from catalogs baked into the image (ADR 0016)
- Run the catalog as a hosted service that Prism3D queries

## Decision Outcome

Chosen option: "Build the catalog in its own repository, publish it as static files, and have Prism3D read them while running", because the catalog is built once, stays current without a new image, costs nothing to host, and Prism3D can still run offline.

**Built in its own repository.** The scraper repository (burdick-dev/filament-datasheets, renamed when this lands) builds the whole catalog. It starts from OFDB and adds makers' data sheets, makers' stores, OpenPrintTag and FilamentColors.xyz, by the rules ADR 0016 and its amendments set: which source wins, how colors match, ids and aliases, printed test pieces only, and the automated checks. It also reads its own previous catalog, so an entry a source removes stays in. Builds run on a schedule and land as pull requests gated by the checks. The scraper and its cache stay private.

**What the catalog holds.**
- Every brand, filament and color, with everything known about each: settings, density, transmission distance, sizes and spool weights, data sheets with the quotes values were read from, results by direction, photos as links, and store links.
- **Availability** for each color: on sale, out of stock or discontinued, from the maker's own store where it has one. A color becomes discontinued when its maker stops selling it, not when a source drops it.
- **Product revisions.** A revision is the maker changing the product: a new revision of its data sheet, a "V2" product, or a reformulation that changes its values under the same name. Each revision keeps its own sheet, results and settings, and the date it appeared. A correction to our data, a new photo, or a change in stock is not a revision; it is kept in the catalog's history.
- **Withdrawn ids.** An entry that never existed, such as a product a source invented, is withdrawn: its id stays, marked withdrawn, and is never reused.

**Published as static files.** A public repository publishes each catalog version, under the MIT license with every source credited:
- `manifest.json`: the version, the hash of every file, and the version before it.
- `index.jsonl`: one line per color, with just what matching needs: brand, material, filament, color name, hex and availability.
- One file per brand, `brands/<brand>.jsonl`, with everything else for that brand's filaments and colors.
- History files with past revisions and past values.

Each line is a JSON-LD record. The files share one `@context`, which uses schema.org for products and availability (`InStock`, `OutOfStock`, `Discontinued`), QUDT for units, and the catalog's own published vocabulary for the rest. A reader that ignores `@context` reads plain JSON.

**Read by Prism3D while running.**
- At startup the filament service fetches the manifest and the index, then the brand files of brands its spools use. It fetches any other brand file the first time a page needs it, and keeps what it fetched in memory.
- It checks the manifest on an interval and swaps in a new version whole.
- It checks every file against the manifest's hash. It refuses a version that lacks an id a spool uses, keeps the version it has, and logs why.
- The image carries a copy of the catalog. The service uses it when the published catalog cannot be fetched.
- The catalog lives only in memory. Prism3D's database holds spools and a person's own filaments, which refer to the catalog by id.
- Catalog search in Prism3D finds a filament by brand, material, name and color. Searching across properties belongs to a hosted catalog service, if one is built, not to Prism3D.

**A person's own filaments.** A spool of a filament the catalog lacks points at a filament the person adds. These live in the filament service's database, can be changed and deleted, and are always shown as the person's own. They are never listed in catalog search or on catalog pages. Nothing in Prism3D changes the catalog.

**Spools.** A spool points at exactly one of: a catalog color with the product revision it is, or one of the person's own filaments. A new spool takes the color's current revision unless the person picks another. A spool added before revisions were recorded takes the revision current when the change lands.

### Consequences

- Good, because the catalog can grow to every brand and stay current without a new image.
- Good, because the scraper, the merge and the checks live in one place, and Prism3D only reads.
- Good, because a spool keeps resolving to what it is, whatever its sources later do.
- Good, because the published catalog can be used by anyone, not only Prism3D.
- Bad, because the filament service now fetches while running. The host of the published files learns which brands a workshop has spools of.
- Bad, because telling a revision from a correction is a judgment the catalog build has to make, and it will sometimes be wrong.
- Bad, because a catalog version reaches every Prism3D at once, so a bad version is everyone's problem until the next one. The checks and the refusal rule above are what stand against that.

### Confirmation

- The filament service's tests load a small published catalog from a local server and from the image copy, refuse a version missing a spool's id, and fetch a brand file on first use.
- Review rejects a write to the catalog from Prism3D, a person's filament shown as a catalog entry, and a source merged in Prism3D instead of the catalog build.

## Pros and Cons of the Options

### Built apart and published as static files

- Good, because it is current, cheap to host, and works offline.
- Bad, because the service fetches over the network while running.

### Merged in Prism3D from catalogs in the image

- Good, because nothing is fetched while running.
- Bad, because stock goes stale with the image, and every Prism3D repeats the merge.
- Bad, because the image grows with the catalog.

### A hosted catalog service

- Good, because it can answer any search.
- Bad, because someone has to run it, Prism3D stops working without it, and it sees every search.

## More Information

This decision changes three earlier ones, each by an amendment to its record: [ADR 0016 Amendment 4](0016-merged-filament-catalog.md#amendment-4) moves the merge out of Prism3D, [ADR 0007 Amendment 4](0007-schema-migrations.md#amendment-4) sets what a spool points at, and [ADR 0014 Amendment 3](0014-spoolman-compatible-api.md#amendment-3) keeps the Spoolman API from changing the catalog.

Look at this again if a hosted catalog service is built, or if a workshop cannot reach the published catalog.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.

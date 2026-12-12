# Build the filament catalog apart from Prism3D and bundle it into the image

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-11

## Context and Problem Statement

Prism3D merges the Open Filament Database (OFDB), OpenPrintTag, FilamentColors.xyz and makers' data sheets when the filament service starts (ADR 0016). The catalogs are baked into the image, so a catalog is only as new as the image. Makers' data sheets are already scraped and checked in a separate repository, burdick-dev/filament-datasheets. Every Prism3D repeats the same merge, and the merge rules live in Prism3D while the scraping lives elsewhere.

The catalog should say more than any one source does: what each maker sells, what has been discontinued, and which revision of a product a spool is. 3D Filament Profiles lists 1,252 brands and 38,487 filaments; OFDB has 186 brands and 16,264 colors. A catalog that size needs collecting on its own schedule, from many more sources than Prism3D should know about.

A person must be able to record a spool of a filament the catalog lacks, but must not be able to change the catalog.

Where is the catalog built, how does it reach Prism3D, and how do a person's own filaments stay apart from it?

## Decision Drivers

- The catalog is one thing, built in one place, and every Prism3D reads the same one.
- A source dropping an entry does not drop it from the catalog. A spool's catalog id never stops resolving.
- Stock and price change by the hour. They are looked up live, never stored in the catalog.
- Prism3D never fetches the catalog while it runs, and keeps working without a network.
- Prism3D searches the catalog only to match a spool to a known filament. It shows everything known about that filament.
- A person's own filaments are never shown as catalog entries.
- Every value names its source, and only openly licensed sources are used (ADR 0016).

## Considered Options

- Build the catalog in its own repository, publish it to GHCR, and bundle it into the image at build time
- The same, with Prism3D fetching the catalog from GHCR while it runs
- Keep merging in Prism3D from catalogs baked into the image (ADR 0016)
- Run the catalog as a hosted service that Prism3D queries

## Decision Outcome

Chosen option: "Build the catalog in its own repository, publish it to GHCR, and bundle it into the image at build time", because the catalog is built once and costs nothing to host, and Prism3D fetches nothing while it runs.

**Built in its own repository.** [burdick-dev/prism3d-filament-catalog](https://github.com/burdick-dev/prism3d-filament-catalog), named burdick-dev/filament-datasheets until 2026-12-12, builds the whole catalog. It starts from OFDB and adds makers' data sheets, makers' stores, OpenPrintTag and FilamentColors.xyz, by the rules ADR 0016 and its amendments set: which source wins, how colors match, ids and aliases, printed test pieces only, and the automated checks.

**A reference dataset in the repository.** What has been collected lives in `catalog.db`, a [DoltLite](https://github.com/dolthub/doltlite) file committed in the repository: SQLite with Dolt's commits, branches and diffs. Every change to it is a Dolt commit, so its history answers what was known and when. It records when each source was last checked, so a run fetches only what is stale. An entry a source stops listing is kept and marked with the day it went missing; nothing is deleted because a source dropped it. Raw sheets are not in it; they are cached by their hash.

**Collected by pull request.**
- A scheduled workflow fetches what is stale, writes it to `catalog.db` as a Dolt commit, and opens a pull request with the run's own token. It opens none while an earlier one is still open.
- The pull request's checks are the repository's tests, the automated value checks, and a guard. The guard fails a change that does not descend from main's Dolt commit, or that removes a brand, filament or color, and writes what changed to the run's summary. A collector refuses a source's snapshot that drops more than a small share of what it listed before.
- The pull request merges itself when every check passes. Main accepts changes only by pull request with those checks.
- The repository's code, readers, curated inputs and tests are in git beside `catalog.db`. The repository can stay private.

**What the catalog holds.**
- Every brand, filament and color, with everything known about each: settings, density, transmission distance, sizes and spool weights, data sheets with the quotes values were read from, results by direction, photos as links, and store links.
- **Discontinued.** A color becomes discontinued when its maker stops selling it, from the maker's own store or site where it has one, not when a source drops it.
- **Store links**, not stock. Each color keeps its maker's product page and the store's own id for it, so stock and price can be looked up live. Stock and price are never in the catalog.
- **Product revisions.** A revision is the maker changing the product: a new revision of its data sheet, a "V2" product, or a reformulation that changes its values under the same name. Each revision keeps its own sheet, results and settings, and the date it appeared. A correction to our data, a new photo, or a change in stock is not a revision; it is kept in the catalog's history.
- **Withdrawn ids.** An entry that never existed, such as a product a source invented, is withdrawn: its id stays, marked withdrawn, and is never reused.

**Published to GHCR.** A `catalog-<version>` tag publishes the catalog at that commit as an OCI artifact, `ghcr.io/burdick-dev/filament-catalog:<version>`, and moves `:latest` to it. The package is public, under the MIT license with every source credited. Each file is one layer:
- `catalog.sqlite`: a plain SQLite copy of the catalog at that commit, without Dolt history. This is what Prism3D reads.
- `manifest.json`: the version, and the hash of every file.
- `index.jsonl` and one file per brand, `brands/<brand>.jsonl`: the same catalog as JSONL, for readers other than Prism3D.

Tagging is a person's step for now; it can be automated after a merge later.

Each JSONL line is a JSON-LD record. The files share one `@context`, which uses schema.org for products and `Discontinued`, QUDT for units, and the catalog's own published vocabulary for the rest. A reader that ignores `@context` reads plain JSON.

**Bundled into Prism3D's image.**
- The image build pulls `catalog.sqlite` from `ghcr.io/burdick-dev/filament-catalog`, at `:latest` unless the build names a version, checks it against its digest, and puts it in the image. The image's labels record the catalog version.
- At startup the filament service loads `catalog.sqlite` into an in-memory SQLite database and answers every catalog question from it with SQL. It fetches no catalog while it runs.
- Stock and price are looked up live from the maker's store, through the color's store link, when a page shows them. A lookup that fails shows them as unknown and changes nothing else. Nothing about stock is stored.
- A newer catalog reaches a workshop with a newer image. Once images are published on merge, a catalog tag starts a Prism3D image build.
- The catalog lives only in memory. Prism3D's database holds spools and a person's own filaments, which refer to the catalog by id.
- A spool whose color the bundled catalog lacks, such as one added from a newer image before a rollback, keeps its reference unchanged and shows that its catalog entry is unavailable. Nothing rewrites or drops a spool's reference because the catalog in use lacks it.
- Catalog search in Prism3D finds a filament by brand, material, name and color. Searching across properties belongs to a hosted catalog service, if one is built, not to Prism3D.

**A person's own filaments.** A spool of a filament the catalog lacks points at a filament the person adds. These live in the filament service's database, can be changed and deleted, and are always shown as the person's own. They are never listed in catalog search or on catalog pages. Nothing in Prism3D changes the catalog.

**Spools.** A spool points at exactly one of: a catalog color with the product revision it is, or one of the person's own filaments. A new spool takes the color's current revision unless the person picks another. A spool added before revisions were recorded takes the revision current when the change lands.

### Consequences

- Good, because the catalog can grow to every brand without Prism3D knowing its sources.
- Good, because the scraper, the merge and the checks live in one place, and Prism3D only reads.
- Good, because a spool keeps resolving to what it is, whatever its sources later do.
- Good, because the published catalog can be used by anyone, not only Prism3D.
- Bad, because discontinued states are only as current as the image. A workshop that does not update sees an older catalog.
- Bad, because showing stock means Prism3D calls makers' stores while it runs, and a store learns that a workshop looked.
- Bad, because the whole catalog is in the image, perhaps 30 to 60 MB at 3D Filament Profiles' scale.
- Bad, because `catalog.db` is a binary file in git. Its diffs are read with SQL, not on GitHub, and the repository grows with every change in the world. A day's changes to 6% of OFDB's colors added about 50 KB packed in the proof.
- Bad, because DoltLite is in beta.
- Bad, because telling a revision from a correction is a judgment the catalog build has to make, and it will sometimes be wrong.
- Bad, because a bad catalog version reaches every image built from it. The checks and guard are what stand against that, and an image can be rebuilt against an earlier version.

### Confirmation

- The filament service's tests load a small `catalog.sqlite` into memory, and show a spool whose color it lacks as unavailable without changing the spool.
- The data repository's guard job and collector tests cover keeping entries and refusing broken snapshots.
- Review rejects a write to the catalog from Prism3D, a person's filament shown as a catalog entry, and a source merged in Prism3D instead of the catalog build.

## Pros and Cons of the Options

### Built apart, bundled at build time

- Good, because it is cheap to host, and Prism3D fetches nothing while running.
- Good, because the collection runs on the repository's own Actions token, with no credential to keep.
- Bad, because the catalog is only as current as the image.

### Built apart, fetched while running

- Good, because discontinued states stay current without a new image.
- Bad, because the service fetches while running, GHCR learns which brands a workshop uses, and a restart without the registry falls back to an older copy.

### Merged in Prism3D from catalogs in the image

- Good, because nothing is fetched while running.
- Bad, because every Prism3D repeats the merge.
- Bad, because the image grows with the catalog.

### A hosted catalog service

- Good, because it can answer any search.
- Bad, because someone has to run it, Prism3D stops working without it, and it sees every search.

## More Information

This decision changes three earlier ones, each by an amendment to its record: [ADR 0016 Amendment 4](0016-merged-filament-catalog.md#amendment-4) moves the merge out of Prism3D, [ADR 0007 Amendment 4](0007-schema-migrations.md#amendment-4) sets what a spool points at, and [ADR 0014 Amendment 3](0014-spoolman-compatible-api.md#amendment-3) keeps the Spoolman API from changing the catalog.

The shape was proven in burdick-dev/prism3d-filament-catalog #8 and #9: a collect run opened its own pull request, the guard passed, it merged itself, and a tag published `catalog-2026.12.12.1` to GHCR.

Look at this again if a hosted catalog service is built, if DoltLite does not hold up, or if discontinued states go stale between images often enough to matter.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.

# Build the filament catalog apart from Prism3D and bundle it into the image

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-11

## Context and Problem Statement

Prism3D merges the Open Filament Database (OFDB), OpenPrintTag, FilamentColors.xyz and makers' data sheets when the filament service starts, by the rules of ADR 0016. The catalogs are baked into the image, so a catalog is only as new as the image. Makers' data sheets are already scraped and checked in a separate repository, burdick-dev/filament-datasheets. Every Prism3D repeats the same merge, and the merge rules live in Prism3D while the scraping lives elsewhere.

The catalog should say more than any one source does: what each maker sells, what has been discontinued, and which revision of a product a spool is. 3D Filament Profiles lists 1,252 brands and 38,487 filaments; OFDB has 186 brands and 16,264 colors. A catalog that size needs collecting on its own schedule, from many more sources than Prism3D should know about.

A person must be able to record a spool of a filament the catalog lacks, but must not be able to change the catalog.

Where is the catalog built, how does it reach Prism3D, and how does a spool of a filament it lacks stay apart from it?

## Decision Drivers

- The catalog is one thing, built in one place, and every Prism3D reads the same one.
- A source dropping an entry does not drop it from the catalog. A spool's catalog id never stops resolving.
- Stock and price change by the hour, and differ by store and region. They are never stored in the catalog.
- Prism3D never fetches the catalog while it runs, and keeps working without a network.
- Prism3D searches the catalog only to match a spool to a known filament. It shows everything known about that filament.
- A custom spool is never shown as a catalog entry.
- Every value names its source, and only openly licensed sources are used (ADR 0016).

## Considered Options

- Build the catalog in its own repository, publish it to GHCR, and bundle it into the image at build time
- The same, with Prism3D fetching the catalog from GHCR while it runs
- Keep merging in Prism3D from catalogs baked into the image (ADR 0016)
- Run the catalog as a hosted service that Prism3D queries

## Decision Outcome

Chosen option: "Build the catalog in its own repository, publish it to GHCR, and bundle it into the image at build time", because the catalog is built once and costs nothing to host, and Prism3D fetches nothing while it runs.

**Built in its own repository.** [burdick-dev/prism3d-filament-catalog](https://github.com/burdick-dev/prism3d-filament-catalog), named burdick-dev/filament-datasheets until 2026-12-12, builds the whole catalog. It starts from OFDB and adds makers' data sheets, makers' stores, OpenPrintTag and FilamentColors.xyz. Its rules, such as which source wins, how colors match, ids and aliases, and its checks, are documented there (ADR 0016).

**A reference dataset in the repository.** What has been collected lives in `catalog.db`, a [DoltLite](https://github.com/dolthub/doltlite) file committed in the repository: SQLite with Dolt's commits, branches and diffs. Every change to it is a Dolt commit, so its history answers what was known and when. It records when each source was last checked, so a run fetches only what is stale. An entry a source stops listing is kept and marked with the day it went missing; nothing is deleted because a source dropped it. Raw sheets are not in it; they are cached by their hash.

**Collected by pull request.**
- A scheduled workflow fetches what is stale, writes it to `catalog.db` as a Dolt commit, and opens a pull request with the run's own token. It opens none while an earlier one is still open.
- The pull request's checks are the repository's tests, the automated value checks, and a guard. The guard fails a change that does not descend from main's Dolt commit, or that removes a brand, filament or color, and writes what changed to the run's summary. A collector refuses a source's snapshot that drops more than a small share of what it listed before.
- The pull request merges itself when every check passes. Main accepts changes only by pull request with those checks.
- The repository's code, readers, curated inputs and tests are in git beside `catalog.db`. The repository can stay private.

**What the catalog holds.**
- Every brand, filament and color, with everything known about each: settings, density, transmission distance, sizes and spool weights, data sheets with the quotes values were read from, results by direction, photos as links, and store links.
- **Discontinued.** A color becomes discontinued when its maker stops selling it, from the maker's own store or site where it has one, not when a source drops it.
- **Store links**, not stock. Each color keeps its maker's product page and the store's own id for it. Stock and price are never in the catalog.
- **Product revisions.** A revision is the maker changing the product: a new revision of its data sheet, a "V2" product, or a reformulation that changes its values under the same name. Each revision keeps its own sheet, results and settings, and the date it appeared. A correction to our data or a new photo is not a revision; it is kept in the catalog's history.
- **Withdrawn ids.** An entry that never existed, such as a product a source invented, is withdrawn: its id stays, marked withdrawn, and is never reused.

**Published to GHCR.** A `catalog-<version>` tag publishes the catalog at that commit as an OCI artifact, `ghcr.io/burdick-dev/filament-catalog:<version>`, and moves `:latest` to it. The package is public, under the MIT license with every source credited. Each file is one layer:
- `catalog.sqlite`: a plain SQLite copy of the catalog at that commit, without Dolt history. This is what Prism3D reads.
- `manifest.json`: the version, and the hash of every file.
- `index.jsonl` and one file per brand, `brands/<brand>.jsonl`: the same catalog as JSONL, for readers other than Prism3D.

Tagging is a person's step for now; it can be automated after a merge later.

Each JSONL line is a JSON-LD record. The files share one `@context`, which uses schema.org for products and `Discontinued`, QUDT for units, and the catalog's own published vocabulary for the rest. A reader that ignores `@context` reads plain JSON.

**Bundled into Prism3D's image.**
- The image build pulls `catalog.sqlite` from `ghcr.io/burdick-dev/filament-catalog`, at the tag and digest pinned in the repository, never `:latest`, checks it against its digest, and puts it in the image. Dependabot proposes each new catalog as a pull request that moves the pin, so a catalog whose schema Prism3D does not read fails that pull request's checks instead of every build.
- At startup the filament service loads `catalog.sqlite` into an in-memory SQLite database and answers every catalog question from it with SQL. It fetches no catalog while it runs.
- Prism3D does not show stock or price yet. Showing them, from the stores a workshop chooses and for its region, is a later decision (#158); it will look them up live through the catalog's store links and store nothing about them.
- A newer catalog reaches a workshop with a newer image. Once images are published on merge, a catalog tag starts a Prism3D image build.
- The catalog lives only in memory. Prism3D's database holds spools, each with its own copy of what the catalog had for it, and a linked spool's catalog id.
- A spool whose color the bundled catalog lacks, such as one added from a newer image before a rollback, keeps its reference and its copy unchanged. One with no copy yet shows that its catalog entry is unavailable until a catalog that has the color is loaded. Nothing rewrites or drops a spool's reference because the catalog in use lacks it.
- Catalog search in Prism3D finds a filament by brand, material, name and color. Searching across properties belongs to a hosted catalog service, if one is built, not to Prism3D.

**Custom spools.** A spool of a filament or color the catalog lacks is a custom spool: it has its own copy of its values, as every spool does, and no link to the catalog. There are no separate own filaments. A custom spool is never listed in catalog search or on catalog pages. When the catalog gains a color that matches it, Prism3D suggests the link, and a person confirms it, for one spool or for several of the same color at once. The match is ADR 0016's, with one tolerance for typing: when the hexes are close, a word of at least 4 letters one edit from the catalog's (a letter added, left out, changed, or two neighbours swapped) counts as the catalog's word. Without close hexes only the same words match. The same words beat near misses, which beat words that only hold or are held by the color's. The catalog build and printer slots do not use this tolerance. Linking lists each value both have that differs, once for each distinct value among the spools, with the catalog's chosen until the person picks the spool's. A value kept from the spool, and a value only the spool has, become the spool's own edits; the rest come from the catalog. Nothing in Prism3D changes the catalog.

**Spools.** A spool carries a copy of everything the catalog has for its color, filament, brand and size, without store links, sheet links or photos, and every list and page reads the spool's copy. A linked spool also points at a catalog color with the product revision it is. When the filament service starts with a catalog, it brings every linked spool's copy up to date with it. A value edited on a spool is the spool's own, wins over the copy, and is never changed by a catalog update. A new spool takes the color's current revision unless the person picks another. A spool added before revisions were recorded takes the revision current when the change lands.

### Consequences

- Good, because the catalog can grow to every brand without Prism3D knowing its sources.
- Good, because the scraper, the merge and the checks live in one place, and Prism3D only reads.
- Good, because a spool keeps resolving to what it is, whatever its sources later do.
- Good, because the published catalog can be used by anyone, not only Prism3D.
- Bad, because discontinued states are only as current as the image. A workshop that does not update sees an older catalog.
- Bad, because the whole catalog is in the image, perhaps 30 to 60 MB at 3D Filament Profiles' scale.
- Bad, because `catalog.db` is a binary file in git. Its diffs are read with SQL, not on GitHub, and the repository grows with every change in the world. A day's changes to 6% of OFDB's colors added about 50 KB packed in the proof.
- Bad, because DoltLite is in beta.
- Bad, because telling a revision from a correction is a judgment the catalog build has to make, and it will sometimes be wrong.
- Bad, because a bad catalog version reaches every image built from it. The checks and guard are what stand against that, and an image can be rebuilt against an earlier version.

### Confirmation

- The filament service's tests load a small `catalog.sqlite` into memory, show a spool whose color it lacks as unavailable without changing the spool, and show a newer catalog updating a linked spool's copy but not a value edited on it.
- The data repository's guard job and collector tests cover keeping entries and refusing broken snapshots.
- Review rejects a write to the catalog from Prism3D, a custom spool shown as a catalog entry, a list or page that reads a spool's values from the catalog instead of its copy, and a source merged in Prism3D instead of the catalog build.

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

This decision changes three earlier ones: [ADR 0016](0016-merged-filament-catalog.md) now runs its merge in the catalog build rather than in Prism3D, [ADR 0007](0007-schema-migrations.md) has a spool keep a copy of its published catalog color and link to it when it has one, and [ADR 0014](0014-spoolman-compatible-api.md) keeps the Spoolman API from changing the catalog.

The shape was proven in burdick-dev/prism3d-filament-catalog #8 and #9: a collect run opened its own pull request, the guard passed, it merged itself, and a tag published `catalog-2026.12.12.1` to GHCR.

Look at this again if a hosted catalog service is built, if DoltLite does not hold up, or if discontinued states go stale between images often enough to matter.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

~~None.~~

~~It starts from OFDB and adds makers' data sheets, makers' stores, OpenPrintTag and FilamentColors.xyz.~~

~~What has been collected lives in `catalog.db`, a [DoltLite](https://github.com/dolthub/doltlite) file committed in the repository: SQLite with Dolt's commits, branches and diffs.~~

~~Every change to it is a Dolt commit, so its history answers what was known and when.~~

~~It records when each source was last checked, so a run fetches only what is stale.~~

~~Raw sheets are not in it; they are cached by their hash.~~

~~A scheduled workflow fetches what is stale, writes it to `catalog.db` as a Dolt commit, and opens a pull request with the run's own token. It opens none while an earlier one is still open.~~

~~The pull request's checks are the repository's tests, the automated value checks, and a guard. The guard fails a change that does not descend from main's Dolt commit, or that removes a brand, filament or color, and writes what changed to the run's summary. A collector refuses a source's snapshot that drops more than a small share of what it listed before.~~

~~The pull request merges itself when every check passes. Main accepts changes only by pull request with those checks.~~

~~The repository's code, readers, curated inputs and tests are in git beside `catalog.db`. The repository can stay private.~~

~~Bad, because `catalog.db` is a binary file in git. Its diffs are read with SQL, not on GitHub, and the repository grows with every change in the world. A day's changes to 6% of OFDB's colors added about 50 KB packed in the proof.~~

~~Bad, because DoltLite is in beta.~~

~~The data repository's guard job and collector tests cover keeping entries and refusing broken snapshots.~~

~~Look at this again if a hosted catalog service is built, if DoltLite does not hold up, or if discontinued states go stale between images often enough to matter.~~

This ADR decides only what Prism3D relies on: the catalog is built outside Prism3D, in [burdick-dev/prism3d-filament-catalog](https://github.com/burdick-dev/prism3d-filament-catalog); it is published as a versioned OCI artifact whose `catalog.sqlite` Prism3D reads with an exact schema; and Prism3D bundles one version at build time and never writes to it. Which sources the catalog uses, how it collects, stores and versions its data, and how its changes are checked and merged are that repository's decisions, documented in its README, and can change without amending this ADR.

Look at this again if a hosted catalog service is built, or if discontinued states go stale between images often enough to matter.

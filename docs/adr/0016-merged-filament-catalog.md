# Merge four open catalogs into one filament catalog

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-11

## Context and Problem Statement

The filament catalog has been the Open Filament Database (OFDB) snapshot alone. ADR 0007 lets a spool point at an "Open Filament Database identity", and ADR 0014 says "the catalogue is the Open Filament Database snapshot, not SpoolmanDB". OFDB has no Lab values, measured transmission distance, photos or Pantone codes. It also lacks many colors that other open catalogs have. The approved filament page and color page (#123, step 5.5) show each value with the catalog it came from.

Which catalogs are merged, which one wins a value, and how is the same color recognized in each?

## Decision Drivers

- Every value shown names its source, and every source is credited.
- Only catalogs with an open license are used.
- Slicer profiles and printers are not catalog sources. A spool can override catalog values.
- A spool's catalog id must not change from one image to the next.
- The image carries its data. Nothing is fetched while the service runs.

## Considered Options

- OFDB as the base, filled in and added to from OpenPrintTag, SpoolmanDB and FilamentColors.xyz, merged when the service starts
- OFDB as the base, with the others only filling values of OFDB's own colors
- OFDB alone

## Decision Outcome

Chosen option: "OFDB as the base, filled in and added to from OpenPrintTag, SpoolmanDB and FilamentColors.xyz, merged when the service starts", because the catalog covers more spools, and each value still says where it came from.

**Sources.** The image build fetches each catalog and puts it under `/usr/share/filament/catalog/`, with its license:

| Source | License | What the build stores |
|---|---|---|
| OFDB | MIT | `all.json`, unchanged |
| OpenPrintTag | MIT | each YAML file in the repository's `data/brands`, `data/materials` and `data/material-packages`, gathered into one JSON file and otherwise unchanged |
| SpoolmanDB | MIT | `filaments.json`, unchanged |
| FilamentColors.xyz | CC BY 4.0 | every swatch from `/api/swatch/`, gathered into one JSON file and otherwise unchanged |

3D Filament Profiles, the HueForge library and makers' data sheets are not sources, because none has an open license.

**Which source wins.** OFDB wins every value it has. A value it lacks comes from OpenPrintTag, then SpoolmanDB, then FilamentColors.xyz. Each value carries the name of its source. Some values come only from FilamentColors.xyz, because they are measured from a printed swatch: the measured hex and transmission distance, the photos and the swatch's page. They are kept beside the catalog's own hex and transmission distance, not in their place. The photos are linked, not copied, so the browser loads them from filamentcolors.xyz.

**Matching.**
- Brands match on their name, ignoring case and anything but letters and digits.
- A name is compared as a set of words: lower case, letters and digits only, "grey" read as "gray", and without the brand's own words or words such as "filament" and "1.75mm".
- Within a brand, a color matches one whose material, product and color words are the same. It also matches when one set of words contains the other and the two hexes are within 60 of each other, summed over the three channels. The closest hex wins.
- The other catalogs are merged in the order they win. Each color added joins the index, so later catalogs match it instead of adding it again.

**Adding.**
- A color that matches nothing is added to the brand's filament whose name's words it contains the most of. If no filament fits, a new filament named for its product is added, along with a new brand if needed.
- A color that names no product and fits no filament is left out.
- Resins and unpublished swatches are left out.

**IDs.** An added color keeps OpenPrintTag's UUID where it has one. Otherwise, and for an added brand or filament, its ID is a UUIDv5 made from the source and that source's own key. It is the same in every build. When an entry matches a color the catalog already has, the color keeps the entry's ID as an alias. A spool saved while only that source had the color still finds it after a source that wins adds it. An ID names one color. Colors claim their own IDs in the order their sources win, and aliases come after every own ID, so no other source's record can take an ID a color already has.

**Credit.** Every answer that shows catalog data carries one credit naming each catalog the data came from, its license and its address.

**Reading.** The service reads and merges the catalogs once when it starts. Without OFDB the catalog is empty and the service still starts. Without another catalog, that catalog is left out. A catalog that is there but cannot be read stops startup.

### Consequences

- Good, because about 8,900 colors that OFDB lacks become available, and 2,200 colors gain a measured swatch.
- Good, because a correction made at any source reaches the next image.
- Bad, because word matching misses some colors whose names differ more than that between catalogs, and those appear twice.
- Bad, because a product line that OpenPrintTag names only inside its colors' names is grouped under its material, such as "TPU".
- Bad, because a sub-brand that one catalog lists as its own brand, such as Panchroma, does not match the other catalogs' entries under the maker.
- Bad, because the image build depends on four outside sites, and fails when one cannot be reached.

### Confirmation

- The `filament` crate's merged-catalog tests cover each rule above, using a small copy of each catalog.
- Review rejects a value without a source, a catalog without an open license, and a slicer profile or printer used as a source.

## Pros and Cons of the Options

### Filled in and added to

- Good, because the catalog covers more spools.
- Bad, because some duplicates get through.

### Filling OFDB's colors only

- Good, because there are no duplicates.
- Bad, because a color that only another catalog has cannot be picked for a spool.

### OFDB alone

- Good, because there is nothing to match.
- Bad, because the color page would be missing Lab, measured color, photos, Pantone and many colors.

## More Information

This decision changes two earlier ones, each by an amendment to its record. [ADR 0007 Amendment 3](0007-schema-migrations.md#amendment-3) lets a spool point at a merged catalog color instead of an "Open Filament Database identity". [ADR 0014 Amendment 1](0014-spoolman-compatible-api.md#amendment-1) makes its catalog this merged catalog instead of "the Open Filament Database snapshot". The decisions are recorded on #123.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement.

### Amendment 1

- Date: 2026-12-11

Makers' own data sheets become a source, and the one that wins. SpoolmanDB stops being a source (#144).

The Open Filament Database has test results for 15 of its 2,285 filaments, though 797 link a maker's data sheet. A maker's sheet is the most authoritative statement of its own filament's settings and results. SpoolmanDB was added with the other two catalogs and was not weighed on its own; it is no longer wanted.

These sentences are struck:

~~Chosen option: "OFDB as the base, filled in and added to from OpenPrintTag, SpoolmanDB and FilamentColors.xyz, merged when the service starts", because the catalog covers more spools, and each value still says where it came from.~~

~~| SpoolmanDB | MIT | `filaments.json`, unchanged |~~

~~3D Filament Profiles, the HueForge library and makers' data sheets are not sources, because none has an open license.~~

~~**Which source wins.** OFDB wins every value it has. A value it lacks comes from OpenPrintTag, then SpoolmanDB, then FilamentColors.xyz.~~

They are replaced by:

Chosen option: OFDB as the base, filled in and added to from OpenPrintTag and FilamentColors.xyz, with makers' data sheets over them, merged when the service starts.

| Source | License | What the build stores |
|---|---|---|
| Makers' data sheets | MIT | `datasheets.json` as [burdick-dev/filament-datasheets](https://github.com/burdick-dev/filament-datasheets) publishes it, unchanged |

3D Filament Profiles and the HueForge library are not sources, because neither has an open license.

**Makers' data sheets.** burdick-dev/filament-datasheets reads each sheet the Open Filament Database links, and a person reviews every record before it is published. That repository holds the scraper; Prism3D only reads what it publishes. Each record names the Open Filament Database filament it is for, the sheet's address, and the values the sheet gives: density, print settings, drying and test results. Each result keeps the sheet's row it was read from. A record whose filament the catalog does not have is left out, and the service warns about it.

**Which source wins.** A maker's data sheet wins every value it has. Then OFDB, then OpenPrintTag, then FilamentColors.xyz. A sheet's results are taken one property and direction at a time: the sheet's tensile strength along X-Y replaces OFDB's, and a result the sheet does not give keeps its catalog. Each result names its own source. A sheet gives no colors and no sizes, so color ids, aliases and each filament's origin are unchanged.

The credit names the makers' data sheets when a record is used. Until the data repository is public, the image build does not fetch `datasheets.json`, and the service runs without it, as it runs without any catalog but OFDB.

A spool saved from a color only SpoolmanDB had keeps its record and shows with no catalog color, as any spool whose color has left the catalog does. A spool saved from a color another catalog also has still finds it: SpoolmanDB's ids were only ever aliases for those.

### Amendment 2

- Date: 2026-12-11

Makers' data sheets are checked automatically, not by a person, and only results measured on printed test pieces are kept from any source.

No person reads each record against its sheet. A check that runs on every value, every time, is what stands behind the maker's sheet winning. A result from injection-molded bars overstates what a printed part does.

This sentence is struck:

~~**Makers' data sheets.** burdick-dev/filament-datasheets reads each sheet the Open Filament Database links, and a person reviews every record before it is published.~~

It is replaced by:

**Makers' data sheets.** burdick-dev/filament-datasheets reads each sheet the Open Filament Database links. It publishes a value only when the value passes checks that do not depend on the reader that took it. The result's quote must appear in the sheet word for word, and must hold the value, its ±, its unit and its direction. The value must be within what its property can be. It must agree with the Open Filament Database where both give it. The scraper holds back a value that fails, and the repository's CI fetches every sheet again and fails on any published value that does not pass.

This paragraph is added after **Which source wins**:

**Only printed test pieces.** A result that depends on how its test piece was made is kept only when its source says the pieces were printed. That covers tensile, flexural and impact strength, elongation, heat deflection and Vicat softening, whether the result comes from a maker's sheet or from OFDB. Properties of the plastic itself are kept either way: density, melt flow, melting point, glass transition, crystallization and water absorption.

### Amendment 3

- Date: 2026-12-11

The image reads makers' data sheets from the private repository when its build is given a token.

Waiting for the data repository to be public left every image without the data sheets. A build can read a private repository with a token passed as a build secret, which is used to fetch and is kept out of the image.

This sentence is struck:

~~Until the data repository is public, the image build does not fetch `datasheets.json`, and the service runs without it, as it runs without any catalog but OFDB.~~

It is replaced by:

The image build reads burdick-dev/filament-datasheets at `main` and gathers its records into `datasheets.json`, with its license, when the build is given a GitHub token that can read that repository. The token is a build secret: it is used to fetch and is in no layer of the image. A build without a token, such as CI's, leaves the data sheets out, and the service runs without them, as it runs without any catalog but OFDB.

### Amendment 4

- Date: 2026-12-11

The catalog is merged and published outside Prism3D, and Prism3D reads the published catalog while running ([ADR 0018](0018-published-filament-catalog.md)).

The merge rules above still hold. They run in the catalog build instead of in the filament service, which keeps every Prism3D on the same catalog and lets stock and discontinued states stay current without a new image.

These sentences are struck:

~~- The image carries its data. Nothing is fetched while the service runs.~~

~~Chosen option: OFDB as the base, filled in and added to from OpenPrintTag and FilamentColors.xyz, with makers' data sheets over them, merged when the service starts.~~

~~**Reading.** The service reads and merges the catalogs once when it starts. Without OFDB the catalog is empty and the service still starts. Without another catalog, that catalog is left out. A catalog that is there but cannot be read stops startup.~~

~~The image build reads burdick-dev/filament-datasheets at `main` and gathers its records into `datasheets.json`, with its license, when the build is given a GitHub token that can read that repository. The token is a build secret: it is used to fetch and is in no layer of the image. A build without a token, such as CI's, leaves the data sheets out, and the service runs without them, as it runs without any catalog but OFDB.~~

They are replaced by:

Chosen option: OFDB as the base, filled in and added to from OpenPrintTag and FilamentColors.xyz, with makers' data sheets over them, merged by the catalog build and published (ADR 0018).

**Reading.** The filament service reads the published catalog as ADR 0018 sets out, and the copy in its image when the published one cannot be fetched. It merges nothing itself.

# Use the filament catalog from prism3d-filament-catalog

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-11

## Context and Problem Statement

The filament catalog has been the Open Filament Database (OFDB) snapshot alone: a spool (ADR 0007) could point only at an OFDB identity, and the Spoolman-compatible API (ADR 0014) served the OFDB snapshot. OFDB lacks many colors, values and makers' own data that other open sources have. The approved filament page and color page (#123, step 5.5) show each value with the source it came from.

Where does Prism3D's filament catalog come from, and what does Prism3D rely on it for?

## Decision Drivers

- Every value shown names its source, and every source is credited.
- A spool's catalog id must not change from one image to the next.
- The image carries its data. Nothing is fetched while the service runs.

## Considered Options

- The catalog [prism3d-app/prism3d-filament-catalog](https://github.com/prism3d-app/prism3d-filament-catalog) builds and publishes
- OFDB alone

## Decision Outcome

Chosen option: "The catalog prism3d-app/prism3d-filament-catalog builds and publishes" ([ADR 0018](0018-published-filament-catalog.md)), because it covers more spools than OFDB, and each value still says where it came from.

Which sources the catalog uses, which one wins a value, how it matches colors, how it checks makers' data, and how it gives ids are that repository's decisions, documented there. Prism3D does not repeat them.

Prism3D relies on the catalog for three things:

- **Sources.** Every value and every result names its source, and the catalog lists every source with its license and address. The filament service refuses a catalog naming a source Prism3D does not know.
- **Credit.** Every answer that shows catalog data carries one credit naming each source the data came from, its license and its address.
- **Ids.** A color id the catalog has published never stops resolving: a color that gains a new id keeps the old one as an alias. A spool saved from a color that has since left the catalog, such as one only SpoolmanDB had, keeps its record and shows with no catalog color.

**Reading.** The filament service loads the catalog bundled in its image, as ADR 0018 sets out. It merges nothing itself.

### Consequences

- Good, because the catalog covers many more colors and values than OFDB, and a correction at any source reaches the next catalog.
- Good, because Prism3D carries no merge or scraping rules.
- Bad, because what Prism3D shows depends on another repository's rules, reviewed there.

### Confirmation

- `filament-service check-catalog` refuses a catalog whose sources Prism3D does not know, or whose aliases name another color's own id or a color the catalog lacks.
- Review rejects a value shown without its source.

## Pros and Cons of the Options

### The published catalog

- Good, because the catalog covers more spools.
- Bad, because some duplicates get through.

### OFDB alone

- Good, because there is nothing to build.
- Bad, because the color page would be missing Lab, measured color, photos, Pantone and many colors.

## More Information

This decision changes two earlier ones. [ADR 0007](0007-schema-migrations.md) lets a spool point at a color of this catalog, where it once pointed at an Open Filament Database identity. [ADR 0014](0014-spoolman-compatible-api.md) serves this catalog through the Spoolman API, where it once served the Open Filament Database snapshot. The decisions are recorded on #123.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.

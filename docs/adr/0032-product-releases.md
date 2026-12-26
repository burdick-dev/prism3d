# Use one calendar version sequence and publish only affected products

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-26

## Context and Problem Statement

[ADR 0006](0006-helm-and-compose.md#product-and-distribution-are-separate-choices)
defines four products, not four independent source trees. A correction to Filament
inventory belongs in both Filament by Prism3D and the full Workshop. It should not
ask someone running only Printers to back up, restart or upgrade anything.
How do we identify a release without making every product release in lockstep?

## Decision Drivers

- A version reported by a user must identify one reviewed source commit.
- The release owner needs to know which installations change and why.
- Installers need explicit compatibility and recovery information, not a guess based
  on how much a version number changed.
- Previewing documentation and publishing software are different operations.

## Considered Options

- One repository-wide semantic version and a new package for every product.
- Independent product versions and release schedules.
- One calendar version sequence with selective publication.

## Decision Outcome

Chosen option: **one calendar version sequence with selective publication**.
Use calendar versions starting with the **next alpha**, not at beta. Keep
[`v0.1.0-alpha.1`](https://github.com/prism3d-app/prism3d/releases/tag/v0.1.0-alpha.1),
its artifacts and its installation instructions intact. Never rename or reuse a tag.

### Version and cadence

Use `YYYY.M.R` for a stable release. `YYYY` is the four-digit year, `M` the month
from 1 to 12, and `R` the repository-wide revision within that month, starting at
zero. Use decimal numbers without leading zeroes. Compare numbers, not strings.
Git tags add `v`; package versions do not. This fits Helm's three-number syntax
without assigning major, minor or patch compatibility meaning to those numbers.

Choose the calendar month in UTC when planning the release line. Development
builds use `-dev.N`; alpha, beta and release candidates use `-alpha.N`, `-beta.N`
and `-rc.N` respectively. Start each counter at 1 for each base version and stage.
The stable version has no suffix. Each **complete** version identifies one immutable
commit, even if a later candidate for the same base version includes more changes.
Record the actual publication date separately. Retrying a build does not allocate
a new version or recalculate the month.

For example, if the next alpha is planned in December 2026, its first tag is
`v2026.12.0-alpha.1`. A second alpha for that line is `v2026.12.0-alpha.2`.
The first new line in January starts at `2027.1.0`. These are examples, not a
publication schedule or authorization to tag.

Publish prereleases when ready. Once stable, aim for monthly feature releases,
skip months with nothing to ship, and publish maintenance fixes as needed.
Release security fixes as soon as verified. If a fix takes a revision planned for
an upcoming release, replan the pending work on a later revision. Never move a
channel backward or replace an already published artifact.

### What gets a new version

Compare the reviewed candidate with the last successfully published revision of
**each product on the target channel**, not just the previous Git tag. A failed
or skipped release does not move that baseline. Consider the code, contracts,
assets, dependencies, migrations and packaging that each product actually ships.
Reuse CI ownership knowledge, but do not equate a test selection with an update.
Missing history or uncertain impact requires review, not a silent skip.

| Change, assuming no other affected consumers | Products to publish |
| --- | --- |
| Filament inventory or bundled Filament Help | Workshop and Filament |
| Standalone Filament packaging only | Filament |
| Workshop-only Production workflow | Workshop |
| Shared sign-in fix | Every product shipping that code |
| Website-only content or contributor docs | No application products |

The release owner reviews a dry run with the source SHA and reasons for each
selection. Allow explicit inclusion; an exclusion needs a recorded reason and
review. No selection means no application release. Each affected product takes
the same new version across its supported distributions. Unchanged products keep
their versions, downloads and rolling channel references. Gaps are expected.
Do not create a new package, change an update feed or notify users for a no-op.

The Workshop is built, tested and upgraded as one product from one commit.
It does not assemble independently selected standalone versions. For example,
if Filament and Workshop advance from `2027.1.0` to `2027.1.1`, standalone
Printers and Projects can remain on `2027.1.0` without being out of date.

### Release record and compatibility

The release manifest records the release, channel, UTC date and full commit SHA.
For every product, distinguish updated, unchanged and unavailable. Record the
actual product version and source SHA, supported distributions, immutable image
digests, charts, downloads and checksums. Carry unchanged entries forward rather
than inventing packages at the newest tag. Only a verified, successfully published
record advances the baseline. Retries must reconcile partial writes first.

Group release notes by product. Record breaking changes, supported upgrade paths
or fresh-install requirements, migrations, backups, manual steps and recovery
guidance explicitly. The release owner verifies these declarations. Calendar
versions do not change [API versions](0021-public-filament-api.md), internal
contracts, [migration histories](0007-schema-migrations.md), configuration schemas
or backup formats. Each keeps its own compatibility rules.

Use the manifest for installation links and product-specific update decisions.
The installed version and bundled Help describe the installed product. The
[public site](0030-help-and-published-docs.md#the-site) has its own build identity;
a separately approved documentation correction must not advance application
versions. This does not enable automatic update checks or change deployment approval.

### Consequences

- Good, because one release tag identifies the source across products without
  forcing unrelated installations to upgrade.
- Bad, because release planning must preserve reliable history for each product
  and channel, and compatibility needs explicit review.

### Confirmation

Verify numeric ordering at month and year boundaries and reject malformed versions
before publication. Exercise shared, standalone-only, skipped and no-op changes.
Check that the selected packages, notes and website match the manifest and that
failed and delayed runs cannot overwrite a version or regress a channel.

## Pros and Cons of the Options

### Repository-wide semantic versions for every package

Simple to publish, but a version change alone cannot tell a Printers user whether
a Filament fix matters to them.

### Independent product versions

Each product can count its own releases, but the same number could describe
different source commits and complicate support.

### One calendar sequence with selective publication

Each complete version maps to one commit and the calendar gives a release line
context. Readers need the product matrix to distinguish a skipped version from
a missed update.

## More Information

Track rollout in [#949](https://github.com/prism3d-app/prism3d/issues/949).
The [alpha pipeline](../../deploy/alpha/README.md) adopts the numbering first.
Until selective publishing is verified it still builds the existing package set.
This decision does not enable additional channels or claim that every target
distribution ships today.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.

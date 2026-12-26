# Architecture decision records

An ADR records one decision that later code has to follow. It is not a product brief and not a ticket. Prism3D uses [MADR](https://adr.github.io/madr/) sections, with the status written in the document rather than in front matter, so a later change can strike a line.

Number files `0001-short-title.md`. Do not renumber a record.

## Proposed until Milestone 1

No record is accepted before Milestone 1 ships. Until then every record stays `proposed`, including after the pull request that adds it merges, and a later change edits the record in place in its own pull request.

## Immutable once accepted

After a record is accepted, do not edit its context, options, outcome, or consequences. A change is an amendment appended to that same record. The amendment quotes the sentence it changes, strikes that sentence, and writes the replacement under it. The struck text stays. This is a constitution, not a rewrite.

A new numbered record is only for a new decision. It may cite an amendment. It does not replace the old text by deletion.

Copy [the template](template.md). Status is `proposed` until Milestone 1, then `accepted`.

## Records

- [0001 One Rust service owns printer connections](0001-runtime-baseline.md)
- [0002 License the workshop under the AGPL](0002-agpl.md)
- [0003 Build the services from crates, and load no plugins at runtime](0003-compile-time-crates.md)
- [0004 The web app signs in with passkeys on local profiles](0004-oidc-sign-in.md)
- [0005 Test owned infrastructure for real and other protocols from fixtures](0005-testing-trophy.md)
- [0006 Distribute four releases through Compose, Helm and Home Assistant](0006-helm-and-compose.md)
- [0007 Give each data-owning app its own database, and migrate it with SQLx](0007-schema-migrations.md)
- [0008 Offer the workshop as frontends on one origin](0008-frontend-composition.md)
- [0009 Start a print only through a confirmed command](0009-sliced-file-event.md)
- [0010 Compose each release from Rust modules in one application process](0010-running-services.md)
- [0011 Keep each setting in the service that acts on it](0011-settings.md)
- [0012 Describe printer errors in Prism3D's own messages and levels](0012-printer-errors.md)
- [0013 Give Observations one workshop time-series database per installation](0013-sampled-readings.md)
- [0014 Serve a Spoolman-compatible API from the filament service](0014-spoolman-compatible-api.md)
- [0015 Share one Filament module between standalone and bundled releases](0015-filament-service-process.md)
- [0016 Use the filament catalog from prism3d-filament-catalog](0016-merged-filament-catalog.md)
- [0017 The filament service draws catalog and library labels](0017-filament-labels.md)
- [0018 Build the filament catalog apart from Prism3D and bundle it into the image](0018-published-filament-catalog.md)
- [0019 Place spools where they physically are, and let printers record the moves they see](0019-physical-places.md)
- [0020 Keep server data in TanStack Query and refresh it from a change stream](0020-server-data-and-change-stream.md)
- [0021 Offer a versioned public filament API, and serve Spoolman's API over it](0021-public-filament-api.md)
- [0022 Ship the filament app bundled with Prism3D or on its own](0022-filament-product.md)
- [0023 Keep projects in a per-person app whose files carry their origin](0023-project-app.md)
- [0024 Browse and import models through per-person connectors](0024-model-connectors.md)
- [0025 Follow a caller's address back through trusted proxies, and join the tailnet](0025-trusted-proxies-and-tailscale.md)
- [0026 Add spools from an invoice, an order email or a photo](0026-spools-from-invoices.md)
- [0027 Keep AI accounts personal and share credential-free local models](0027-one-ai-provider.md)
- [0028 Observe and guide drying without operating the dryer](0028-drying-sessions.md)
- [0029 Share managed file storage without sharing ownership of records](0029-managed-storage.md)
- [0030 Write help once, and show it in the app and on prism3d.app](0030-help-and-published-docs.md)
- [0031 Check tokens and shared components against Figma, and review visual changes without baselines](0031-figma-source-of-truth.md)
- [0032 Use one calendar version sequence and publish only affected products](0032-product-releases.md)

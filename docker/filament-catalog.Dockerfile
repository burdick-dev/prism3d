# The filament catalog the image bundles (ADR 0018), pinned by tag and digest. This file is never
# built. The image build's catalog stage reads the reference on the FROM line below, and Dependabot
# proposes a newer catalog by moving it. A newer catalog may change the schema Prism3D reads: its
# pull request then fails check-catalog until crates/filament/src/catalog/schema.sql matches.
# Catalogs have calendar versions, YYYY.M.R; the numbered ones before them are older.
FROM ghcr.io/burdick-dev/filament-catalog:21@sha256:086621a14e126527ddd77a3c15b5dbca0629d73b8baeb90140afbd6839d048db

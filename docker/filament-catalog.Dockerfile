# The filament catalog the image bundles (ADR 0018), pinned by tag and digest. This file is never
# built. The image build's catalog stage reads the reference on the FROM line below, and Dependabot
# proposes a newer catalog by moving it. A newer catalog may change the schema Prism3D reads: its
# pull request then fails check-catalog until crates/filament/src/catalog/schema.sql matches.
FROM ghcr.io/burdick-dev/filament-catalog:2026.12.12.4@sha256:25e531e3728237f574fd670b9766d2cae7d067f6a34344dc04b7c94db1eb5426

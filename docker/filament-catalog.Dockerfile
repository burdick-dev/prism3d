# The filament catalog the image bundles (ADR 0018), pinned by tag and digest. This file is never
# built. The image build's catalog stage reads the reference on the FROM line below, and Dependabot
# proposes a newer catalog by moving it. A newer catalog may change the schema Prism3D reads: its
# pull request then fails check-catalog until crates/filament/src/catalog/schema.sql matches.
FROM ghcr.io/burdick-dev/filament-catalog:2026.12.12.3@sha256:1f98f0801137517528f0094041032cb052900a8b5131400acd06c35f06b9046a

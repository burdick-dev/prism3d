# The filament catalog the image bundles (ADR 0018), pinned by tag and digest. This file is never
# built. The image build's catalog stage reads the reference on the FROM line below, and Dependabot
# proposes a newer catalog by moving it. A newer catalog may change the schema Prism3D reads: its
# pull request then fails check-catalog until crates/filament/src/catalog/schema.sql matches.
FROM ghcr.io/burdick-dev/filament-catalog:2026.12.12.2@sha256:107f01430991503b4366cfe1ecf9c386f97243d9bcbdebbc65ae70ca9a3e4567

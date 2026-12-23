# The filament catalog the image bundles (ADR 0018), pinned by tag and digest. This file is never
# built. The image build's catalog stage reads the reference on the FROM line below, and Dependabot
# proposes a newer catalog by moving it. A newer catalog may change the schema Prism3D reads: its
# pull request then fails check-catalog until crates/filament/src/catalog/schema.sql matches.
# Catalogs are numbered 1, 2, 3…; the date-named ones before them are older.
FROM ghcr.io/burdick-dev/filament-catalog:20@sha256:992b36e93fe753f8e22617aa106aaf9e35b11819df00d9f8b8cef162d86cb3e8

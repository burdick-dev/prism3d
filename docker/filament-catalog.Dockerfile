# The filament catalog the image bundles (ADR 0018), pinned by tag and digest. This file is never
# built. The image build's catalog stage reads the reference on the FROM line below, and Dependabot
# proposes a newer catalog by moving it. A newer catalog may change the schema Prism3D reads: its
# pull request then fails check-catalog until crates/filament/src/catalog/schema.sql matches.
# Catalogs are numbered 1, 2, 3…; the date-named ones before them are older.
FROM ghcr.io/burdick-dev/filament-catalog:9@sha256:18b3570ad0b327fa710a2eefd4b12fe09442adb8b27885368c632b864877c23b

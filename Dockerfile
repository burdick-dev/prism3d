# The filament catalog (ADR 0018) is pulled from GHCR at `latest` unless FILAMENT_CATALOG_VERSION
# names a tag such as 2026.12.12.1, or a manifest digest. The image's labels record it.
ARG FILAMENT_CATALOG_VERSION=latest
ARG FILAMENT_CATALOG_REPOSITORY=ghcr.io/burdick-dev/filament-catalog

FROM rust:1-bookworm AS rust
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates crates
RUN cargo build --release --locked -p prism3d -p filament-service

FROM oven/bun:1 AS web
WORKDIR /src/web
COPY web/package.json web/bun.lock ./
RUN bun install --frozen-lockfile
COPY web/ ./
RUN bun run build

# The Open Filament Database (MIT) with its license, for the printer service's filament details.
# The filament catalog does not carry the Bambu filament ids those details are matched by. ADD
# fetches each file again when it changes, so every image carries the data as it was on the day
# it was built.
FROM oven/bun:1 AS ofdb
WORKDIR /src
ADD https://api.openfilamentdatabase.org/json/all.json.gz /src/all.json.gz
ADD https://raw.githubusercontent.com/SimplyPrint/open-filament-database/main/LICENSE /src/LICENSE

# The filament catalog burdick-dev/prism3d-filament-catalog publishes (ADR 0018): catalog.sqlite.gz
# checked against its digests, its manifest, and its license and credits. A build at
# `latest` reuses the catalog it cached; name a version, or build with --no-cache-filter catalog,
# to take a newer one.
FROM ghcr.io/oras-project/oras:v1.3.1@sha256:96ef3b6ddc71d8a6b7bcdae517f6b696bcb4f8abac4ea62beec1ee482f433a83 AS catalog
ARG FILAMENT_CATALOG_VERSION
ARG FILAMENT_CATALOG_REPOSITORY
USER root
RUN apk add --no-cache jq
COPY docker/fetch-catalog.sh /usr/local/bin/fetch-catalog
RUN sh /usr/local/bin/fetch-catalog "$FILAMENT_CATALOG_REPOSITORY" "$FILAMENT_CATALOG_VERSION" /catalog

# The printer service keeps only what its filament details show.
FROM oven/bun:1 AS filaments
WORKDIR /src
COPY --from=ofdb /src/all.json.gz /src/LICENSE /src/
COPY scripts/filaments.ts scripts/
RUN bun scripts/filaments.ts /out /src/all.json.gz /src/LICENSE

# The filament service. Compose builds this target; it is reached only through the proxy.
FROM debian:bookworm-slim AS filament
ARG FILAMENT_CATALOG_VERSION
ARG FILAMENT_CATALOG_REPOSITORY
LABEL dev.burdick.prism3d.filament-catalog.version=$FILAMENT_CATALOG_VERSION \
      dev.burdick.prism3d.filament-catalog.repository=$FILAMENT_CATALOG_REPOSITORY
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
COPY --from=rust /src/target/release/filament-service /usr/local/bin/filament-service
# The filament catalog, unpacked into memory at startup (ADR 0018). The service checks it here as it
# would at startup, against its manifest's sha256 and every row, so an image never carries a
# catalog it would refuse.
COPY --from=catalog /catalog/catalog.sqlite.gz /catalog/manifest.json /usr/share/filament/catalog/
COPY --from=catalog /catalog/licenses/ /usr/share/filament/licenses/
RUN ["filament-service", "check-catalog", "/usr/share/filament/catalog"]
# The filament app (ADR 0008), served at /filament.
COPY --from=web /src/web/dist-filament /usr/share/filament/web
# Figtree, which the service carries to draw labels (ADR 0017), and its license.
COPY crates/filament/fonts/OFL.txt /usr/share/filament/licenses/figtree-OFL.txt
RUN useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin filament
USER filament
ENV FILAMENT_BIND=0.0.0.0:8080
ENV FILAMENT_CATALOG=/usr/share/filament/catalog
EXPOSE 8080
ENTRYPOINT ["filament-service"]

# The printer service, and the image's default target.
FROM debian:bookworm-slim AS prism3d
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
COPY docker/entrypoint.sh /entrypoint.sh
COPY --from=rust /src/target/release/prism3d /usr/local/bin/prism3d
COPY --from=web /src/web/dist /app/web/dist
COPY --from=filaments /out/ /usr/share/prism3d/
RUN chmod +x /entrypoint.sh \
    && useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin prism3d
USER prism3d
ENV PRISM3D_WEB_ROOT=/app/web/dist
ENV PRISM3D_BIND=0.0.0.0:8080
ENV PRISM3D_FILAMENTS=/usr/share/prism3d/filaments.json
EXPOSE 8080
ENTRYPOINT ["/entrypoint.sh"]

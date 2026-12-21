# syntax=docker/dockerfile:1
# The filament catalog (ADR 0018) is pulled from GHCR at the tag and digest pinned in
# docker/filament-catalog.Dockerfile, unless FILAMENT_CATALOG_REFERENCE names another reference.
ARG FILAMENT_CATALOG_REFERENCE=

FROM rust:1-bookworm AS rust-source
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
# Compile dependencies before copying application code. Cargo needs a target for each
# manifest. Remove both the stand-ins and their build products so even a source tree
# older than this layer (a restored CI cache) always builds the real services.
COPY --parents crates/*/Cargo.toml ./
RUN set -eu; \
    for crate in crates/*; do mkdir "$crate/src"; touch "$crate/src/lib.rs"; done; \
    for service in prism3d filament-service project-service; do \
        echo 'fn main() {}' > "crates/$service/src/main.rs"; \
    done; \
    cargo build --release --locked -p prism3d -p filament-service; \
    cargo build --release --locked -p project-service; \
    cargo clean --release -p prism3d -p prism3d-identity -p filament -p filament-service -p project-service; \
    rm -r crates

# Cargo parses every workspace member even when building only one service.
# Keep the unused manifests valid, but fail if a new dependency is missing its
# real source instead of silently linking a stand-in.
COPY --parents crates/*/Cargo.toml ./
RUN set -eu; \
    for crate in crates/*; do \
        mkdir "$crate/src"; \
        echo 'compile_error!("missing service build input in Dockerfile");' > "$crate/src/lib.rs"; \
    done

# Build in parallel from the same dependencies without unifying features. Projects
# enables another rustls provider; filament enables serde_json's preserve_order.
# Copy whole production crates so build scripts, migrations and fonts travel
# with their service. Integration tests and test-support don't ship.
FROM rust-source AS rust
COPY --parents --exclude=crates/*/tests --exclude=crates/filament-service/api \
    crates/prism3d crates/identity crates/filament crates/filament-service ./
RUN cargo build --release --locked -p prism3d -p filament-service

FROM rust-source AS project-rust
COPY --parents --exclude=crates/*/tests crates/project-service ./
RUN cargo build --release --locked -p project-service

# Seed both builds in one CI cache without requiring either image to build the other.
FROM scratch AS rust-cache
COPY --from=rust /src/target/release/prism3d /src/target/release/filament-service /
COPY --from=project-rust /src/target/release/project-service /

FROM oven/bun:1 AS web
WORKDIR /src/web
COPY web/package.json web/bun.lock ./
RUN bun install --frozen-lockfile
COPY web/ ./
ARG VITE_PRISM3D_VERSION
ARG VITE_PRISM3D_BUILD
ARG VITE_PRISM3D_PUBLISHED
ARG VITE_PRISM3D_RELEASE_TAG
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
# checked against its digests, its manifest, and its license and credits. The reference is read
# from docker/filament-catalog.Dockerfile, so moving the pin there is what takes a new catalog.
FROM ghcr.io/oras-project/oras:v1.5.0@sha256:c5ae490bc6a3a095a6400107134433414bce6bf7f95610eaff1b82d8c935d4d4 AS catalog
ARG FILAMENT_CATALOG_REFERENCE
USER root
RUN apk add --no-cache jq
COPY docker/fetch-catalog.sh /usr/local/bin/fetch-catalog
COPY docker/filament-catalog.Dockerfile /usr/local/share/filament-catalog.Dockerfile
# FILAMENT_CATALOG_REFERENCE reaches the script as an environment variable, as every ARG does.
RUN sh /usr/local/bin/fetch-catalog /usr/local/share/filament-catalog.Dockerfile /catalog

# The printer service keeps only what its filament details show.
FROM oven/bun:1 AS filaments
WORKDIR /src
COPY --from=ofdb /src/all.json.gz /src/LICENSE /src/
COPY scripts/filaments.ts scripts/
RUN bun scripts/filaments.ts /out /src/all.json.gz /src/LICENSE

# The filament service. Compose builds this target; it is reached only through the proxy.
FROM debian:bookworm-slim AS filament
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
# Leave FILAMENT_BIND unset so standalone selects loopback and bundled uses the proxy network.
ENV FILAMENT_CATALOG=/usr/share/filament/catalog
EXPOSE 8080
ENTRYPOINT ["filament-service"]

# Bundled Projects is reached only through the proxy.
FROM debian:bookworm-slim AS projects
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin projects
COPY --from=project-rust /src/target/release/project-service /usr/local/bin/project-service
COPY --from=web /src/web/dist-projects /usr/share/projects/web
USER projects
ENV PROJECT_BIND=0.0.0.0:8080
ENV PROJECT_WEB_ROOT=/usr/share/projects/web
EXPOSE 8080
ENTRYPOINT ["project-service"]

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
    && useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin prism3d \
    && install -d -o prism3d -g prism3d -m 700 /var/lib/prism3d/settings
USER prism3d
ENV PRISM3D_WEB_ROOT=/app/web/dist
ENV PRISM3D_BIND=0.0.0.0:8080
ENV PRISM3D_FILAMENTS=/usr/share/prism3d/filaments.json
EXPOSE 8080
ENTRYPOINT ["/entrypoint.sh"]

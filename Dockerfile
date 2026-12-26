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
COPY --parents crates/*/Cargo.toml shared/*/Cargo.toml host/service/Cargo.toml apps/*/service/Cargo.toml storage/service/Cargo.toml observations/service/Cargo.toml ./
RUN set -eu; \
    for crate in crates/* shared/* host/service apps/*/service storage/service observations/service; do mkdir "$crate/src"; touch "$crate/src/lib.rs"; done; \
    for service in crates/prism3d apps/filament/service apps/projects/service; do \
        echo 'fn main() {}' > "$service/src/main.rs"; \
    done; \
    cargo build --release --locked -p prism3d -p filament-service; \
    cargo build --release --locked -p project-service; \
    cargo clean --release -p prism3d -p printer-service -p production-service -p prism3d-host -p prism3d-host-db -p prism3d-identity -p prism3d-ai -p prism3d-home-assistant -p prism3d-home-assistant-protocol -p prism3d-http -p filament -p filament-service -p project-service -p prism3d-storage -p prism3d-contracts -p prism3d-snapshots; \
    rm -r crates host apps shared storage observations

# Cargo parses every workspace member even when building only one service.
# Keep the unused manifests valid, but fail if a new dependency is missing its
# real source instead of silently linking a stand-in.
COPY --parents crates/*/Cargo.toml shared/*/Cargo.toml host/service/Cargo.toml apps/*/service/Cargo.toml storage/service/Cargo.toml observations/service/Cargo.toml ./
RUN set -eu; \
    for crate in crates/* shared/* host/service apps/*/service storage/service observations/service; do \
        mkdir "$crate/src"; \
        echo 'compile_error!("missing service build input in Dockerfile");' > "$crate/src/lib.rs"; \
    done

# Select the same packages as the dependency build to preserve Cargo's feature
# resolution. --bin needs only that service's sources and the shared libraries.
FROM rust-source AS printer-rust
COPY --parents --exclude=crates/*/tests --exclude=apps/filament/service/api --exclude=host/service/tests --exclude=apps/*/service/tests --exclude=storage/service/tests --exclude=shared/snapshots/tests \
    crates/prism3d crates/host-db crates/identity crates/ai crates/home-assistant crates/filament apps/filament/service crates/contracts \
    host/service apps/printers/service apps/production/service shared/http shared/home-assistant shared/snapshots storage/service ./
# Use the release build's version in the host as well as in About. Never trust
# a browser-supplied version, or use the workspace crate version for updates.
ARG VITE_PRISM3D_VERSION
ARG VITE_PRISM3D_PUBLISHED
RUN cargo build --release --locked -p prism3d -p filament-service --bin prism3d

FROM rust-source AS filament-rust
COPY --parents --exclude=crates/*/tests --exclude=apps/filament/service/api --exclude=apps/filament/service/tests --exclude=storage/service/tests --exclude=shared/snapshots/tests \
    apps/filament/service crates/host-db crates/identity crates/ai crates/home-assistant crates/filament crates/contracts \
    host/service shared/http shared/home-assistant shared/snapshots storage/service ./
ARG VITE_PRISM3D_VERSION
ARG VITE_PRISM3D_PUBLISHED
RUN cargo build --release --locked -p prism3d -p filament-service --bin filament-service

# Projects enables another rustls provider. Keep its feature set separate.
FROM rust-source AS project-rust
COPY --parents --exclude=apps/projects/service/tests --exclude=crates/contracts/tests --exclude=storage/service/tests --exclude=shared/snapshots/tests \
    apps/projects/service crates/contracts shared/snapshots storage/service ./
RUN cargo build --release --locked -p project-service

# Cargo examples also build Host's development dependencies, including Storage
# and test-support, which embeds the Machines PostgreSQL migrations.
FROM rust-source AS projects-fixture-rust
COPY --parents --exclude=crates/*/tests --exclude=host/service/tests --exclude=storage/service/tests --exclude=shared/snapshots/tests \
    crates/host-db crates/identity crates/ai crates/home-assistant crates/filament crates/contracts crates/test-support \
    host/service shared/http shared/home-assistant shared/snapshots storage/service apps/printers/service/migrations/postgres ./
RUN cargo build --release --locked -p prism3d-host --example projects_host

# Match the runtime COPY instructions below. --link makes each executable an
# independent layer that a fresh builder can reuse without unpacking Cargo.
FROM scratch AS rust-cache
COPY --link --from=printer-rust /src/target/release/prism3d /usr/local/bin/
COPY --link --from=filament-rust /src/target/release/filament-service /usr/local/bin/
COPY --link --from=project-rust /src/target/release/project-service /usr/local/bin/
COPY --link --from=projects-fixture-rust /src/target/release/examples/projects_host /usr/local/bin/projects-host

FROM oven/bun:1 AS web
WORKDIR /src
COPY --parents package.json bun.lock apps/*/web/package.json host/web/package.json shared/web/package.json site/package.json ./
RUN bun install --frozen-lockfile
COPY --parents apps/*/web apps/*/help host/web shared/web /src/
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

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

# Both products carry the same catalog, web assets and licenses.
FROM scratch AS filament-assets
COPY --from=catalog /catalog/catalog.sqlite.gz /catalog/manifest.json /usr/share/filament/catalog/
COPY --from=catalog /catalog/licenses/ /usr/share/filament/licenses/
COPY --from=web /src/host/web/dist-release/filament /usr/share/filament/web
COPY crates/filament/fonts/OFL.txt /usr/share/filament/licenses/figtree-OFL.txt

# Standalone Filament, reached only through its proxy.
FROM runtime AS filament
COPY --link --from=filament-rust /src/target/release/filament-service /usr/local/bin/
COPY --from=filament-assets /usr/share/filament/ /usr/share/filament/
# Each product checks the catalog using the same loader it uses at startup.
RUN ["filament-service", "check-catalog", "/usr/share/filament/catalog"]
RUN useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin filament \
    && install -d -o filament -g filament -m 0700 /var/lib/filament/database
USER filament
# Standalone defaults to loopback unless the deployment supplies a bind address.
ENV FILAMENT_CATALOG=/usr/share/filament/catalog
EXPOSE 8080
ENTRYPOINT ["filament-service"]

# Bundled and standalone Projects are reached only through their trusted proxy.
FROM runtime AS projects
RUN useradd --system --user-group --uid 10001 --no-create-home --shell /usr/sbin/nologin projects \
    && install -d -o projects -g projects -m 0700 \
        /var/lib/project-storage /var/lib/project-storage/library
COPY --link --from=project-rust /src/target/release/project-service /usr/local/bin/
COPY --from=web /src/host/web/dist-release/projects /usr/share/projects/web
COPY --from=web /src/host/web/dist-release/projects-standalone /usr/share/projects/standalone-web
USER projects
ENV PROJECT_BIND=0.0.0.0:8080
ENV PROJECT_WEB_ROOT=/usr/share/projects/web
ENV PROJECT_STORAGE_DATA_DIR=/var/lib/project-storage
EXPOSE 8080
ENTRYPOINT ["project-service"]

FROM runtime AS projects-host-fixture
COPY --link --from=projects-fixture-rust /src/target/release/examples/projects_host /usr/local/bin/projects-host
COPY --from=web /src/host/web/dist-release/projects-standalone/index.html /usr/share/projects/standalone-web/index.html
RUN useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin projects-host \
    && install -d -o projects-host -g projects-host -m 0700 /var/lib/projects-host/database
USER projects-host
ENV PRISM3D_WEB_ROOT=/usr/share/projects/standalone-web
ENTRYPOINT ["projects-host"]

# Both workshop images run the same service as an unprivileged user.
FROM runtime AS printer-service
# Timelapse encoding and playback metadata. Device access is still opt-in.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ffmpeg \
    && rm -rf /var/lib/apt/lists/*
COPY deploy/container/entrypoint.sh /entrypoint.sh
COPY --link --from=printer-rust /src/target/release/prism3d /usr/local/bin/
COPY --from=web /src/host/web/dist-release/workshop /app/web/dist
COPY --from=web /src/host/web/dist-release/projects/index.html /app/web/dist/projects/index.html
COPY --from=web /src/host/web/dist-release/projects/with-workflow.html /app/web/dist/projects/with-workflow.html
COPY --from=filaments /out/ /usr/share/prism3d/
COPY --from=filament-assets /usr/share/filament/ /usr/share/filament/
RUN chmod +x /entrypoint.sh \
    && useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin prism3d \
    && install -d -o prism3d -g prism3d -m 0700 /var/lib/prism3d/settings /var/lib/prism3d/database \
        /var/lib/prism3d/storage /var/lib/prism3d/storage/clips
USER prism3d
RUN ["prism3d", "check-filament-catalog", "/usr/share/filament/catalog"]
ENV PRISM3D_WEB_ROOT=/app/web/dist
ENV PRISM3D_BIND=0.0.0.0:8080
ENV PRISM3D_FILAMENTS=/usr/share/prism3d/filaments.json
ENV FILAMENT_CATALOG=/usr/share/filament/catalog
ENV FILAMENT_WEB_ROOT=/usr/share/filament/web
EXPOSE 8080
ENTRYPOINT ["/entrypoint.sh"]

# Keep the existing Compose target for USB and test-pattern deployments.
FROM printer-service AS prism3d-usb

FROM printer-service AS prism3d

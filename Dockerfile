# Makers' data sheets come from burdick-dev/prism3d-filament-catalog, which is private. A build given a
# token reads it; one without leaves the data sheets out, and the service runs without them, as it
# runs without any catalog but OFDB. Compose passes DATASHEETS=-github and the token, as the BuildKit
# secret GIT_AUTH_TOKEN.github.com, only when PRISM3D_GITHUB_TOKEN is set (docs/development).
# BuildKit uses the secret to fetch and keeps it out of every layer.
ARG DATASHEETS=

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

# The Open Filament Database (MIT) with its license. Both images use it; it has a stage of its own
# so the printer image builds from it alone, whatever the other catalogs' sites are doing. ADD
# fetches each file again when it changes, so every image carries the data as it was on the day
# it was built.
FROM oven/bun:1 AS ofdb
WORKDIR /src
ADD https://api.openfilamentdatabase.org/json/all.json.gz /src/all.json.gz
ADD https://raw.githubusercontent.com/SimplyPrint/open-filament-database/main/LICENSE /src/LICENSE

# No data sheets: an empty folder.
FROM oven/bun:1 AS datasheets
RUN mkdir -p /out

# The catalog repository at main, its data sheet records gathered into the one file the service
# reads, with its license (MIT). The records are in a DoltLite file, so gathering needs the
# repository's dependencies. ADD fetches main again whenever it moves.
FROM oven/bun:1 AS datasheets-github
ADD https://github.com/burdick-dev/prism3d-filament-catalog.git#main /src/datasheets
RUN mkdir -p /out/licenses \
    && cd /src/datasheets \
    && bun install --frozen-lockfile --production \
    && bun src/gather.ts /out/datasheets.json \
    && install -m 0644 LICENSE /out/licenses/datasheets-LICENSE \
    && chmod 0644 /out/datasheets.json

FROM datasheets${DATASHEETS} AS datasheets-chosen

# The catalogs the filament service merges (ADR 0016), each with its license: the Open Filament
# Database, OpenPrintTag (MIT), FilamentColors.xyz (CC BY 4.0) and, when the build had a token,
# makers' data sheets (MIT). The FilamentColors.xyz API is read by RUN, which runs again whenever
# a file above it changes.
FROM oven/bun:1 AS catalogs
WORKDIR /src
COPY --from=ofdb /src/all.json.gz /src/LICENSE /src/
COPY --from=datasheets-chosen /out/ /catalog/
ADD https://codeload.github.com/OpenPrintTag/openprinttag-database/tar.gz/refs/heads/main /src/openprinttag.tar.gz
COPY scripts/catalogs.ts scripts/
RUN mkdir -p /catalog/licenses /src/openprinttag \
    && gunzip -c /src/all.json.gz > /catalog/ofdb.json \
    && install -m 0644 /src/LICENSE /catalog/licenses/ofdb-LICENSE \
    && tar -xzf /src/openprinttag.tar.gz -C /src/openprinttag --strip-components=1 \
    && bun scripts/catalogs.ts openprinttag /src/openprinttag/data /catalog/openprinttag.json \
    && install -m 0644 /src/openprinttag/LICENSE /catalog/licenses/openprinttag-LICENSE \
    && bun scripts/catalogs.ts filamentcolors /catalog/filamentcolors.json \
    && printf '%s\n' \
        'Swatch data and photo links from FilamentColors.xyz (https://filamentcolors.xyz),' \
        'licensed under CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/).' \
        'Prism3D matches the swatches to catalog colors; the data is otherwise unchanged.' \
        > /catalog/licenses/filamentcolors-LICENSE \
    && chmod 0644 /catalog/*.json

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
# The catalogs the filament service merges, with their licenses (ADR 0016).
COPY --from=catalogs /catalog/ /usr/share/filament/catalog/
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

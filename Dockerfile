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

# Filament details come from the Open Filament Database (MIT). ADD fetches each file again when it
# changes, so every image carries the data as it was on the day it was built.
FROM debian:bookworm-slim AS ofd
WORKDIR /src
ADD https://api.openfilamentdatabase.org/json/all.json.gz /src/all.json.gz
ADD https://raw.githubusercontent.com/SimplyPrint/open-filament-database/main/LICENSE /src/LICENSE
# The filament service's catalogue is the whole snapshot, so it does not wait on the trimming below.
RUN mkdir /catalogue \
    && gunzip -c /src/all.json.gz > /catalogue/catalogue.json \
    && install -m 0644 /src/LICENSE /catalogue/LICENSE

# The printer service keeps only what its filament details show.
FROM oven/bun:1 AS filaments
WORKDIR /src
COPY --from=ofd /src/all.json.gz /src/LICENSE /src/
COPY scripts/filaments.ts scripts/
RUN bun scripts/filaments.ts /out /src/all.json.gz /src/LICENSE

# The filament service. Compose builds this target; it is reached only through the proxy.
FROM debian:bookworm-slim AS filament
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
COPY --from=rust /src/target/release/filament-service /usr/local/bin/filament-service
# The whole Open Filament Database snapshot, with its licence, for the catalogue.
COPY --from=ofd /catalogue/ /usr/share/filament/
# The filament app (ADR 0008), served at /filament.
COPY --from=web /src/web/dist-filament /usr/share/filament/web
RUN useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin filament
USER filament
ENV FILAMENT_BIND=0.0.0.0:8080
ENV FILAMENT_CATALOGUE=/usr/share/filament/catalogue.json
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

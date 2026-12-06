FROM rust:1-bookworm AS rust
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates crates
RUN cargo build --release --locked -p prism3d

FROM oven/bun:1 AS web
WORKDIR /src/web
COPY web/package.json web/bun.lock ./
RUN bun install --frozen-lockfile
COPY web/ ./
RUN bun run build

FROM oven/bun:1
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /opt/sandbox
COPY e2e/server/package.json e2e/server/bun.lock ./
RUN bun install --frozen-lockfile
COPY e2e/server/server.ts ./
COPY e2e/entrypoint.sh /entrypoint.sh
COPY --from=rust /src/target/release/prism3d /usr/local/bin/prism3d
COPY --from=web /src/web/dist /app/web/dist
RUN chmod +x /entrypoint.sh
ENV PRISM3D_WEB_ROOT=/app/web/dist
ENV PRISM3D_BIND=0.0.0.0:8080
EXPOSE 8080 9090
ENTRYPOINT ["/entrypoint.sh"]

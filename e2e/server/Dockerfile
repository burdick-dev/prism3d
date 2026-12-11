FROM oven/bun:1
WORKDIR /opt/sandbox
COPY package.json bun.lock ./
RUN bun install --frozen-lockfile
COPY server.ts ./
EXPOSE 9090
# The image's own unprivileged user. The server only reads its files and listens above 1024.
USER bun
CMD ["bun", "server.ts"]

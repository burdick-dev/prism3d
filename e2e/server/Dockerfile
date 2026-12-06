FROM oven/bun:1
WORKDIR /opt/sandbox
COPY package.json bun.lock ./
RUN bun install --frozen-lockfile
COPY server.ts ./
EXPOSE 9090
CMD ["bun", "server.ts"]

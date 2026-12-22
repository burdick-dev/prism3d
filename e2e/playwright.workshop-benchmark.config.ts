import { defineConfig } from "@playwright/test";

const port = Number(process.env["WORKSHOP_BENCH_PORT"] ?? 18652);
if (!Number.isInteger(port) || port < 1024 || port > 65535 || [8080, 9090, 18080, 18081].includes(port)) {
  throw new Error("Use a dedicated loopback port for the disposable benchmark workshop.");
}

export default defineConfig({
  testMatch: "workshop.bench.ts",
  workers: 1,
  retries: 0,
  timeout: 240_000,
  use: {
    // Opt into Chrome's full headless implementation using Playwright's pinned Chromium.
    channel: "chromium",
    baseURL: `http://localhost:${port}`,
  },
});

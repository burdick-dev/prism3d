import { resolve } from "node:path";
import { defineConfig } from "@playwright/test";

const origin = "http://127.0.0.1:4176";

export default defineConfig({
  testMatch: "viewport-proof.browser.ts",
  workers: 1,
  use: {
    baseURL: origin,
    viewport: { width: 1280, height: 720 },
    screenshot: "only-on-failure",
  },
  webServer: {
    command: "bun e2e/fixtures/viewport/server.ts",
    cwd: resolve(import.meta.dirname, ".."),
    url: `${origin}/plate`,
    gracefulShutdown: { signal: "SIGTERM", timeout: 2_000 },
  },
});

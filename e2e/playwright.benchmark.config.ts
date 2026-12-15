import { defineConfig } from "@playwright/test";

export default defineConfig({
  testMatch: "my-spools.bench.ts",
  globalSetup: "./global-setup.ts",
  workers: 1,
  retries: 0,
  timeout: 120_000,
  use: {
    baseURL: "http://127.0.0.1:18080",
    viewport: { width: 1280, height: 900 },
  },
});

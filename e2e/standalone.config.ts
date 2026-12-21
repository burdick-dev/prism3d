import { defineConfig } from "@playwright/test";

// A fresh standalone database, not the bundled sandbox or its global setup.
export default defineConfig({
  testMatch: "standalone-login.ts",
  workers: 1,
  retries: 0,
  timeout: 60_000,
  use: {
    baseURL: "http://localhost:18080",
    browserName: "chromium",
    trace: "off",
    screenshot: "off",
    video: "off",
  },
});

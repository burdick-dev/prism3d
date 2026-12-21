import { defineConfig } from "@playwright/test";

// No bundled global setup or standalone passkey enrollment.
export default defineConfig({
  testMatch: "ingress-app.ts",
  workers: 1,
  retries: 0,
  timeout: 60_000,
  use: {
    baseURL: "http://localhost:18081",
    browserName: "chromium",
    trace: "off",
    screenshot: "off",
    video: "off",
  },
});

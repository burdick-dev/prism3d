import { defineConfig } from "@playwright/test";
import { composedSandbox } from "./composed-sandbox";

export default defineConfig({
  testMatch: "composed.browser.ts",
  globalSetup: "./composed-setup.config.ts",
  workers: 1,
  forbidOnly: true,
  timeout: 60_000,
  use: { baseURL: composedSandbox().baseURL, browserName: "chromium", trace: "off" },
});

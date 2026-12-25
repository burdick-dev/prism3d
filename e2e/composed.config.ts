import { defineConfig } from "@playwright/test";
import { composedSandbox, reducedSandbox, reductions } from "./composed-sandbox";

export default defineConfig({
  projects: [
    { name: "workshop", testMatch: "composed.browser.ts", use: { baseURL: composedSandbox().baseURL } },
    ...reductions.map((name) => ({
      name,
      testMatch: "reduced-release.ts",
      use: { baseURL: reducedSandbox(name).baseURL },
    })),
  ],
  globalSetup: "./composed-setup.config.ts",
  workers: 1,
  forbidOnly: true,
  timeout: 60_000,
  use: { browserName: "chromium", trace: "off" },
});

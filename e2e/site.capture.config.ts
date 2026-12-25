import { defineConfig } from "@playwright/test";
import workshop from "./playwright.config";

// Run alone in a fresh bundled sandbox, never alongside other tests' workshop data.
export default defineConfig(workshop, {
  testMatch: "site.capture.ts",
  outputDir: "test-results/screenshots",
  workers: 1,
  forbidOnly: true,
  timeout: 120_000,
  use: {
    colorScheme: "light",
    locale: "en-US",
    timezoneId: "UTC",
    deviceScaleFactor: 1,
    reducedMotion: "reduce",
    trace: "off",
  },
});

import { defineConfig } from "@playwright/test";
import { browserOrigin } from "./contracts/settings";

export default defineConfig({
  testDir: "./contracts",
  fullyParallel: true,
  globalSetup: "./contracts/owner-api-setup.config.ts",
  use: { baseURL: browserOrigin, browserName: "chromium" },
  projects: (["filament", "printers"] as const).flatMap((owner) =>
    (["owner", "stand-in"] as const).map((kind) => ({
      name: `${owner}-${kind}`,
      testMatch: `${owner}.browser.ts`,
    })),
  ),
  webServer: {
    command: "bun run contracts/server.ts",
    url: `${browserOrigin}/health`,
  },
});

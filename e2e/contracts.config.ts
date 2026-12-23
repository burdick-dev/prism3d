import { defineConfig } from "@playwright/test";
import { contractOwners } from "./contracts/publications";
import { browserOrigin } from "./contracts/settings";

export default defineConfig({
  testDir: "./contracts",
  fullyParallel: true,
  globalSetup: "./contracts/owner-api-setup.config.ts",
  use: { baseURL: browserOrigin, browserName: "chromium" },
  projects: contractOwners.flatMap((owner) => {
    const suites = owner === "projects" ? [`${owner}-settings`] : [owner, `${owner}-settings`];
    return suites.flatMap((suite) =>
      ["owner", "stand-in"].map((kind) => ({ name: `${suite}-${kind}`, testMatch: `${suite}.browser.ts` })),
    );
  }),
  webServer: {
    command: "bun run contracts/server.ts",
    url: `${browserOrigin}/health`,
    gracefulShutdown: { signal: "SIGTERM", timeout: 5_000 },
  },
});

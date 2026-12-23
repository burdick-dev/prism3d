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
    return suites.flatMap((suite) => [
      { name: `${suite}-owner`, testMatch: [`${suite}.browser.ts`, `${suite}.owner.browser.ts`] },
      { name: `${suite}-stand-in`, testMatch: `${suite}.browser.ts` },
    ]);
  }),
  webServer: {
    command: "bun run contracts/server.ts",
    url: `${browserOrigin}/health`,
    gracefulShutdown: { signal: "SIGTERM", timeout: 5_000 },
  },
});

import { defineConfig } from "@playwright/test";
import { ownerSandbox } from "./owner-session";

const { owner, baseURL } = ownerSandbox();

// These scenarios own real persistence and bytes. Only the official local
// standalone runner starts the service and its disposable database.
export default defineConfig({
  testMatch: [`${owner}-owner.browser.ts`, `${owner}-*.owner.browser.ts`],
  testIgnore: "**/contracts/**",
  globalSetup: "./owner-session.config.ts",
  workers: 1,
  forbidOnly: true,
  timeout: 60_000,
  use: { baseURL, browserName: "chromium", trace: "off", screenshot: "off", video: "off" },
});

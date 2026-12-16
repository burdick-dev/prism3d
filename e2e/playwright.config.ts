import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: ".",
  globalSetup: "./global-setup.ts",
  timeout: 30_000,
  use: {
    // Browsers offer passkeys at localhost, never at a bare IP address.
    baseURL: "http://localhost:8080",
  },
});

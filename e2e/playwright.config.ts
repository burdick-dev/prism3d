import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: ".",
  // Bun runs the unit tests of the helpers here; they are not browser scenarios.
  testIgnore: "**/__tests__/**",
  globalSetup: "./global-setup.ts",
  timeout: 30_000,
  use: {
    // Browsers offer passkeys at localhost, never at a bare IP address.
    baseURL: `http://localhost:${process.env["PRISM3D_E2E_PORT"] ?? "8080"}`,
  },
});

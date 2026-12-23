import { defineConfig } from "@playwright/test";

export default defineConfig({
  testMatch: "printers-bare.browser.ts",
  use: { trace: "retain-on-failure" },
});

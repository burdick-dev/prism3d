import { defineConfig } from "@playwright/test";

export default defineConfig({
  testMatch: "projects-standalone.ts",
  workers: 1,
  retries: 0,
  timeout: 60_000,
  use: {
    baseURL: `http://localhost:${process.env["PROJECTS_E2E_PORT"] ?? "18085"}`,
    trace: "off",
    screenshot: "off",
    video: "off",
  },
});

import { defineConfig } from "@playwright/test";

const project = process.env["COMPOSE_PROJECT_NAME"] ?? "";
const port = Number(process.env["PRISM3D_E2E_PORT"]);
const disposable = /^prism3d-e2e-composed(?:-(?:postgres|mixed))?-[a-f0-9]{8}$/;
if (!disposable.test(project) || !Number.isInteger(port) || port < 1024 || port > 65535) {
  throw new Error("Use tools.e2e.sandbox composed, composed-postgres, or composed-mixed to start a fresh Workshop.");
}

export default defineConfig({
  testMatch: "composed.browser.ts",
  globalSetup: "./composed-setup.config.ts",
  workers: 1,
  forbidOnly: true,
  timeout: 60_000,
  use: { baseURL: `http://localhost:${port}`, browserName: "chromium", trace: "off" },
});

import { defineConfig } from "@playwright/test";
import { ownerSandbox } from "./owner-session";

// A benchmark must never fall back to a developer's running Workshop.
function target() {
  const project = process.env["COMPOSE_PROJECT_NAME"] ?? "";
  if (/^prism3d-e2e-composed-[a-f0-9]{8}$/.test(project)) {
    const port = Number(process.env["PRISM3D_E2E_PORT"]);
    if (!Number.isInteger(port) || port < 1024 || port > 65535) throw new Error("Missing Workshop sandbox port");
    return { owner: "workshop", baseURL: `http://localhost:${port}`, globalSetup: "./composed-setup.config.ts" };
  }
  if (process.env["PRISM3D_E2E_ENGINE"] !== "sqlite") throw new Error("Run interaction benchmarks on SQLite");
  const { owner, baseURL } = ownerSandbox();
  return { owner, baseURL, globalSetup: "./owner-session.config.ts" };
}

const { owner, baseURL, globalSetup } = target();
export default defineConfig({
  testMatch: `${owner}.interaction.bench.ts`,
  globalSetup,
  workers: 1,
  retries: 0,
  forbidOnly: true,
  timeout: 180_000,
  use: { baseURL, browserName: "chromium", viewport: { width: 1280, height: 900 }, trace: "off" },
});

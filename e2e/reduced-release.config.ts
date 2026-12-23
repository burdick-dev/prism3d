import { defineConfig } from "@playwright/test";

const port = Number(process.env["PRISM3D_E2E_PORT"]);
const project = process.env["COMPOSE_PROJECT_NAME"];
if (!Number.isInteger(port) || port < 1024 || port > 65535 || port === 8080 || port === 9090 || !project) {
  throw new Error("Set PRISM3D_E2E_PORT and COMPOSE_PROJECT_NAME for a fresh reduced Workshop sandbox.");
}

export default defineConfig({
  testMatch: "reduced-release.ts",
  use: { baseURL: `http://localhost:${port}`, trace: "off" },
});

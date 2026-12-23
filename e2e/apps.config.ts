import { resolve } from "node:path";
import { defineConfig } from "@playwright/test";
import { appPorts, browserApp } from "./apps/selection";

const app = browserApp(process.env["PRISM3D_BROWSER_APP"]);
const origin = `http://127.0.0.1:${appPorts[app]}`;

export default defineConfig({
  testDir: `./apps/${app}`,
  testMatch: "*.browser.ts",
  forbidOnly: true,
  use: { baseURL: origin },
  webServer: {
    command: "bun run vite --config ../e2e/apps/host.config.ts",
    cwd: resolve(import.meta.dirname, "../web"),
    url: `${origin}/.isolated-ready`,
    reuseExistingServer: false,
  },
});

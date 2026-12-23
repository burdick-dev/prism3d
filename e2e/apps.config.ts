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
    command: "bun run apps/host.ts",
    url: `${origin}/.isolated-ready`,
    reuseExistingServer: false,
    gracefulShutdown: { signal: "SIGTERM", timeout: 5_000 },
  },
});

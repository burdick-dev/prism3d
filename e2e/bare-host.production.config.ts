import { resolve } from "node:path";
import { defineConfig } from "@playwright/test";

const origin = "http://127.0.0.1:4188";

export default defineConfig({
  testMatch: "bare-host.production.browser.ts",
  forbidOnly: true,
  use: { baseURL: origin },
  webServer: {
    command: "bun run --filter @prism3d/host preview --host 127.0.0.1 --port 4188",
    cwd: resolve(import.meta.dirname, ".."),
    env: { PRISM3D_BARE_APP: "production" },
    url: origin,
  },
});

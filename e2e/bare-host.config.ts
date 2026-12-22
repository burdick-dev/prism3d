import { resolve } from "node:path";
import { defineConfig } from "@playwright/test";

const origin = "http://127.0.0.1:4175";

export default defineConfig({
  testMatch: "bare-host.browser.ts",
  use: { baseURL: origin },
  webServer: {
    command: "bun run --filter @prism3d/host preview --host 127.0.0.1 --port 4175",
    cwd: resolve(import.meta.dirname, ".."),
    url: origin,
  },
});

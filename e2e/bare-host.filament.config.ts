import { resolve } from "node:path";
import { defineConfig } from "@playwright/test";

const origin = "http://127.0.0.1:4187";

export default defineConfig({
  testMatch: "bare-host.filament.browser.ts",
  use: { baseURL: origin },
  webServer: {
    command: "python3 -m http.server 4187 --bind 127.0.0.1 --directory host/web/dist",
    cwd: resolve(import.meta.dirname, ".."),
    url: origin,
  },
});

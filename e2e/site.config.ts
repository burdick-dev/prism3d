import { resolve } from "node:path";
import { defineConfig } from "@playwright/test";

const origin = "http://127.0.0.1:4191";

export default defineConfig({
  testMatch: ["site.browser.ts", "site.developers.browser.ts", "site.reference.browser.ts"],
  forbidOnly: true,
  use: { baseURL: origin },
  webServer: {
    command: "python3 -m http.server 4191 --bind 127.0.0.1 --directory site/dist",
    cwd: resolve(import.meta.dirname, ".."),
    url: origin,
    reuseExistingServer: false,
    stderr: "ignore",
  },
});

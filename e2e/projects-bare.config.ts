import { resolve } from "node:path";
import { defineConfig } from "@playwright/test";

const port = Number(process.env["PROJECTS_BARE_PORT"] ?? 18087);
if (!Number.isInteger(port) || port < 1024 || port > 65535) throw new Error("Choose an unused Projects fixture port.");
const origin = `http://127.0.0.1:${port}`;

export default defineConfig({
  testMatch: "projects-bare.browser.ts",
  use: { baseURL: origin },
  webServer: {
    command: `bun run --filter @prism3d/host preview --host 127.0.0.1 --strictPort --port ${port}`,
    cwd: resolve(import.meta.dirname, ".."),
    url: origin,
    env: { PRISM3D_BARE_APP: "projects" },
  },
});

import { resolve } from "node:path";
import { defineConfig } from "@playwright/test";

const port = process.env["PROJECTS_BARE_PORT"] ?? "18087";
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

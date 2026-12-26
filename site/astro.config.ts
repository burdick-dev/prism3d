import { writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { defineConfig } from "astro/config";
import { checkLinks } from "./src/links.ts";
import { preview } from "./src/preview.ts";

export default defineConfig({
  site: preview ? "https://preview.prism3d.app" : "https://prism3d.app",
  output: "static",
  trailingSlash: "always",
  vite: { build: { assetsInlineLimit: 0 } },
  integrations: [
    {
      name: "prism3d-static-site",
      hooks: {
        "astro:build:done": async ({ dir }) => {
          const problems = checkLinks(fileURLToPath(dir));
          if (problems.length) throw new Error(`Invalid site links: ${JSON.stringify(problems)}`);
          // Pages doesn't add its preview noindex header to a project's main branch.
          if (preview) await writeFile(new URL("_headers", dir), "/*\n  X-Robots-Tag: noindex\n", { flag: "wx" });
        },
      },
    },
  ],
});

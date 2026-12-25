import { fileURLToPath } from "node:url";
import { defineConfig } from "astro/config";
import { checkLinks } from "./src/links.ts";

export default defineConfig({
  site: "https://prism3d.app",
  output: "static",
  trailingSlash: "always",
  vite: { build: { assetsInlineLimit: 0 } },
  integrations: [
    {
      name: "prism3d-links",
      hooks: {
        "astro:build:done": ({ dir }) => {
          const problems = checkLinks(fileURLToPath(dir));
          if (problems.length) throw new Error(`Invalid site links: ${JSON.stringify(problems)}`);
        },
      },
    },
  ],
});

import { writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { defineConfig } from "astro/config";
import { indexable, preview, publicSite } from "./src/build.ts";
import { docsHome } from "./src/catalog.ts";
import { checkLinks } from "./src/links.ts";

export default defineConfig({
  site: preview ? "https://preview.prism3d.app" : publicSite,
  output: "static",
  trailingSlash: "always",
  vite: { build: { assetsInlineLimit: 0 } },
  integrations: [
    {
      name: "prism3d-static-site",
      hooks: {
        "astro:build:done": async ({ dir, pages }) => {
          const problems = checkLinks(fileURLToPath(dir));
          if (problems.length) throw new Error(`Invalid site links: ${JSON.stringify(problems)}`);
          // Redirect bookmarks at the edge, before the browser loads any intermediate HTML.
          await writeFile(new URL("_redirects", dir), `/docs ${docsHome.href} 302\n/docs/ ${docsHome.href} 302\n`, {
            flag: "wx",
          });
          if (preview) {
            // Pages doesn't add its preview noindex header to a project's main branch.
            await writeFile(new URL("_headers", dir), "/*\n  X-Robots-Tag: noindex\n", { flag: "wx" });
            await writeFile(new URL("robots.txt", dir), "User-agent: *\nDisallow: /\n", { flag: "wx" });
            return;
          }
          const urls = pages
            .map(({ pathname }) => `/${pathname}`)
            .filter(indexable)
            .sort()
            .map((path) => `  <url><loc>${new URL(path, publicSite).href.replaceAll("&", "&amp;")}</loc></url>`);
          const sitemap = `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls.join("\n")}\n</urlset>\n`;
          await writeFile(new URL("sitemap.xml", dir), sitemap, { flag: "wx" });
          await writeFile(new URL("robots.txt", dir), `User-agent: *\nAllow: /\nSitemap: ${publicSite}/sitemap.xml\n`, {
            flag: "wx",
          });
        },
      },
    },
  ],
});

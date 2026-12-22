import { resolve } from "node:path";
import { defineConfig } from "vite";
import manifest from "../../apps/sample/web/dist/manifest.json" with { type: "json" };
import { type AppManifest, checkManifest } from "../../shared/web/manifest.ts";

const sample: AppManifest = manifest;
checkManifest(sample);
const publication = sample.elements.find(({ tag }) => tag === sample.routes.find(({ path }) => path === "/")?.element);
if (!publication) throw new Error("The bare host needs a published element for the sample's / route");

export default defineConfig({
  base: "./",
  publicDir: "../../apps/sample/web/dist",
  define: { __PUBLICATION__: JSON.stringify(publication) },
  plugins: [
    {
      name: "bare-host-import-map",
      transformIndexHtml: {
        order: "pre",
        handler: () => [
          {
            tag: "script",
            attrs: { type: "importmap" },
            children: JSON.stringify({ imports: { lit: "./lit.js", [publication.module]: `./${publication.script}` } }),
            injectTo: "head-prepend",
          },
        ],
      },
    },
  ],
  build: {
    rolldownOptions: {
      input: { host: resolve(import.meta.dirname, "index.html"), lit: resolve(import.meta.dirname, "lit.ts") },
      preserveEntrySignatures: "strict",
      output: { entryFileNames: "[name].js" },
    },
  },
});

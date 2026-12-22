import { readFileSync, statSync } from "node:fs";
import { resolve } from "node:path";
import { defineConfig } from "vite";
import { importsFor, isAppId, readPublishedApp } from "../../shared/web/src/manifest.ts";

const { PRISM3D_BARE_APP: selectedApp } = process.env;
const shared = { lit: "./lit.js", runtime: "./runtime.js" };
const id = selectedApp ?? "sample";
if (!isAppId(id)) throw new Error(`Invalid bare host app ID: ${id}`);
const artifacts = resolve(import.meta.dirname, "../../apps", id, "web/dist");
const published: unknown = JSON.parse(readFileSync(resolve(artifacts, "manifest.json"), "utf8"));
const manifest = readPublishedApp(published);
if (manifest.id !== id) throw new Error(`Expected manifest for app ${id}, found ${manifest.id}`);
for (const { script, stylesheet } of manifest.elements) {
  for (const asset of [script, stylesheet]) {
    if (!statSync(resolve(artifacts, asset), { throwIfNoEntry: false })?.isFile()) {
      throw new Error(`Missing published asset for ${id}: ${asset}`);
    }
  }
}

export default defineConfig({
  base: "./",
  publicDir: artifacts,
  define: { __BARE_APP__: JSON.stringify(manifest), __BARE_SAMPLE__: id === "sample" },
  plugins: [
    {
      name: "bare-host-import-map",
      transformIndexHtml: {
        order: "pre",
        handler: () => [
          {
            tag: "script",
            attrs: { type: "importmap" },
            children: JSON.stringify({ imports: importsFor([{ manifest, base: "./" }], shared) }),
            injectTo: "head-prepend",
          },
        ],
      },
    },
  ],
  build: {
    rolldownOptions: {
      input: {
        host: resolve(import.meta.dirname, "index.html"),
        lit: resolve(import.meta.dirname, "lit.ts"),
        runtime: resolve(import.meta.dirname, "../../shared/web/src/runtime/index.ts"),
      },
      preserveEntrySignatures: "strict",
      output: { entryFileNames: "[name].js" },
    },
  },
});

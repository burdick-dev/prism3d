import { resolve } from "node:path";
import { defineConfig } from "vite";
import { importsFor } from "../../shared/web/src/manifest.ts";
import { readAppBuild } from "./app-build.ts";

const { PRISM3D_BARE_APP: id = "filament" } = process.env;
const shared = { lit: "./lit.js", runtime: "./runtime.js" };
const { artifacts, manifest } = readAppBuild(id);

export default defineConfig({
  base: "./",
  publicDir: artifacts,
  define: { __BARE_APP__: JSON.stringify(manifest) },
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

import { resolve } from "node:path";
import { defineConfig } from "vite";
import { checkManifest } from "../../../shared/web/manifest.ts";
import manifest from "./manifest.json" with { type: "json" };

checkManifest(manifest);
const [record] = manifest.elements;
if (!record) throw new Error("The sample app's manifest publishes no element");

export default defineConfig({
  plugins: [
    {
      name: "publish-app-manifest",
      generateBundle(_options, bundle) {
        for (const output of Object.values(bundle)) {
          if (output.type !== "chunk") continue;
          const bundledLit = Object.keys(output.modules).find((id) =>
            /\/node_modules\/(?:lit|lit-html|lit-element|@lit|@lit-labs)\//.test(id),
          );
          if (bundledLit) this.error("App bundles must use the host's Lit via the 'lit' import");
        }
        this.emitFile({ type: "asset", fileName: "manifest.json", source: JSON.stringify(manifest) });
      },
    },
  ],
  build: {
    lib: {
      entry: resolve(import.meta.dirname, "src/elements/record/record.ts"),
      formats: ["es"],
      fileName: () => record.script,
      cssFileName: record.stylesheet.replace(/\.css$/, ""),
    },
    rolldownOptions: {
      external: ["lit"],
    },
  },
});

import { basename, dirname, resolve } from "node:path";
import type { Plugin, UserConfig } from "vite";
import { requireScopedCss } from "./element-styles.ts";
import {
  type AppManifest,
  elementJob,
  moduleName,
  type PublishedElement,
  readAppManifest,
  readPublishedApp,
} from "./src/manifest.ts";

function elementEntries(manifest: AppManifest, root: string) {
  return Object.fromEntries(
    manifest.elements.map(({ tag }) => {
      const job = elementJob(manifest.id, tag);
      return [tag, resolve(root, "src/elements", job, `${job}.ts`)];
    }),
  );
}

type ElementEntries = Readonly<Record<string, string>>;
type BundleGraph = Readonly<Record<string, BundleNode | undefined>>;
type BundleNode =
  | { readonly type: "asset"; readonly source: string | Uint8Array }
  | {
      readonly type: "chunk";
      readonly isEntry: boolean;
      readonly exports: readonly string[];
      readonly moduleIds: readonly string[];
      readonly imports: readonly string[];
      readonly viteMetadata?: { readonly importedCss: ReadonlySet<string> };
    };

function reachesOtherElement(bundle: BundleGraph, entry: string, otherFolders: readonly string[]) {
  const pending = [entry];
  const seen = new Set<string>();
  for (const name of pending) {
    const chunk = bundle[name];
    if (seen.has(name) || chunk?.type !== "chunk") continue;
    seen.add(name);
    if (chunk.moduleIds.some((module) => otherFolders.some((folder) => module.startsWith(`${folder}/`)))) return true;
    pending.push(...chunk.imports);
  }
  return false;
}

const bundledLit = /\/node_modules\/(?:lit|lit-html|lit-element|@lit|@lit-labs)\//;
const bundledRuntime = /\/(?:shared\/web\/src\/runtime|node_modules\/@tanstack\/query-core)\//;

// Only named exports supplied by host/web/lit.ts resolve through the existing Lit import-map entry.
const hostLitPaths = {
  "lit/async-directive.js": "lit",
  "lit/directives/cache.js": "lit",
  "lit/directives/guard.js": "lit",
  "lit/directives/keyed.js": "lit",
  "lit/directives/live.js": "lit",
  "lit/directives/ref.js": "lit",
  "lit/directives/repeat.js": "lit",
  "lit/directives/style-map.js": "lit",
  "lit/directives/until.js": "lit",
};

function requireExternalSharedModules(bundle: BundleGraph) {
  for (const output of Object.values(bundle)) {
    if (output?.type !== "chunk") continue;
    if (output.moduleIds.some((id) => bundledLit.test(id))) {
      throw new Error("App bundles must use the host's Lit via the 'lit' import");
    }
    if (output.moduleIds.some((id) => bundledRuntime.test(id))) {
      throw new Error("App bundles must use the host's runtime via '@prism3d/shared/runtime'");
    }
  }
}

function emittedStylesheet(bundle: BundleGraph, tag: string, styles: ReadonlySet<string> | undefined) {
  const [stylesheet] = styles ?? [];
  const asset = stylesheet ? bundle[stylesheet] : undefined;
  if (styles?.size !== 1 || !stylesheet || asset?.type !== "asset") {
    throw new Error(`Published element ${tag} needs one emitted stylesheet`);
  }
  requireScopedCss(tag, stylesheet, asset.source);
  return stylesheet;
}

function emittedElement(bundle: BundleGraph, tag: string, id: string, entries: ElementEntries): PublishedElement {
  const script = `elements/${tag}.js`;
  const chunk = bundle[script];
  if (chunk?.type !== "chunk" || !chunk.isEntry || !chunk.exports.includes("element")) {
    throw new Error(`Published element ${tag} needs its own chunk exporting 'element'`);
  }
  const otherFolders = Object.entries(entries)
    .filter(([other]) => other !== tag)
    .map(([, entry]) => dirname(entry));
  if (reachesOtherElement(bundle, script, otherFolders)) {
    throw new Error(`Published element ${tag} eagerly loads another element`);
  }
  const stylesheet = emittedStylesheet(bundle, tag, chunk.viteMetadata?.importedCss);
  return { tag, module: moduleName(id, tag), script, stylesheet };
}

function requirePublishedStyles(bundle: BundleGraph, elements: readonly PublishedElement[]) {
  const published = new Set(elements.map(({ stylesheet }) => stylesheet));
  for (const name of Object.keys(bundle)) {
    if (name.endsWith(".css") && !published.has(name)) throw new Error(`Unpublished element stylesheet: ${name}`);
  }
}

function publishApp(manifest: AppManifest, entries: ElementEntries): Plugin {
  return {
    name: "prism3d-publish-app",
    generateBundle(_options, bundle) {
      requireExternalSharedModules(bundle);
      const elements = manifest.elements.map(({ tag }) => emittedElement(bundle, tag, manifest.id, entries));
      const published = readPublishedApp({ ...manifest, elements });
      requirePublishedStyles(bundle, published.elements);
      this.emitFile({ type: "asset", fileName: "manifest.json", source: JSON.stringify(published) });
    },
  };
}

export function elementApp(root: string, source: unknown): UserConfig {
  const manifest = readAppManifest(source);
  if (basename(dirname(root)) !== manifest.id) throw new Error(`App ID ${manifest.id} must match its folder name`);
  const entries = elementEntries(manifest, root);
  return {
    root,
    plugins: [publishApp(manifest, entries)],
    build: {
      cssCodeSplit: true,
      lib: {
        entry: entries,
        formats: ["es"],
        fileName: (_format, tag) => `elements/${tag}.js`,
      },
      rolldownOptions: {
        external: ["lit", ...Object.keys(hostLitPaths), "@prism3d/shared/runtime"],
        output: { assetFileNames: "elements/[name][extname]", paths: hostLitPaths },
      },
    },
  };
}

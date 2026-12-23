import { readdirSync, readFileSync } from "node:fs";
import { extname, join, posix, relative, resolve, sep } from "node:path";
import type { Plugin, ViteDevServer } from "vite";
import { releaseDocument } from "./release-document.ts";
import { type AssetSurface, releaseApps, releases } from "./releases.ts";
import { releaseManifestId } from "./src/release-manifest.ts";

const sharedEntries = {
  lit: resolve(import.meta.dirname, "lit.ts"),
  runtime: resolve(import.meta.dirname, "../../shared/web/src/runtime/index.ts"),
};

function appFiles(artifacts: string) {
  return readdirSync(artifacts, { recursive: true, withFileTypes: true }).flatMap((entry) => {
    if (!entry.isFile()) return [];
    const path = join(entry.parentPath, entry.name);
    const file = relative(artifacts, path).split(sep).join("/");
    // The emitted manifest has already been consumed; publish its distribution, not a manifest API.
    if (file === "manifest.json") return [];
    return [{ file, path }];
  });
}

function json(data: unknown) {
  return JSON.stringify(data).replaceAll("<", "\\u003c");
}

function bootstrap(document: ReturnType<typeof releaseDocument>) {
  return [
    `<script type="importmap">${json(document.importMap)}</script>`,
    `<script type="application/json" id="${releaseManifestId}">${json(document.manifest)}</script>`,
  ] as const;
}

const mime = new Map([
  [".js", "text/javascript"],
  [".mjs", "text/javascript"],
  [".css", "text/css"],
  [".wasm", "application/wasm"],
]);

function serveAppBuilds(server: ViteDevServer, apps: ReturnType<typeof releaseApps>) {
  // Serve the published app files unchanged. Vite must not rewrite their bare imports.
  const files = new Map(
    apps.flatMap(({ artifacts, base }) =>
      artifacts ? appFiles(artifacts).map(({ file, path }) => [encodeURI(`${base}${file}`), path] as const) : [],
    ),
  );
  server.middlewares.use((request, response, next) => {
    if (request.method !== "GET" && request.method !== "HEAD") return next();
    const [url] = request.url?.split("?") ?? [];
    const file = url && files.get(url);
    if (!file) return next();
    response.setHeader("Content-Type", mime.get(extname(file)) ?? "application/octet-stream");
    response.setHeader("Cache-Control", "no-store");
    response.end(request.method === "HEAD" ? undefined : readFileSync(file));
  });
}

function localPublications(surface: AssetSurface, apps: ReturnType<typeof releaseApps>) {
  return apps.flatMap((app) =>
    surface === app.surface && app.artifacts
      ? appFiles(app.artifacts).map(({ file, path }) => ({ fileName: `assets/${app.folder}${file}`, path }))
      : [],
  );
}

/** Assemble the release document around the existing route entry until its screen moves. */
export function releaseElements(surface: AssetSurface, selection: keyof typeof releases): Plugin[] {
  let apps: ReturnType<typeof releaseApps> = [];
  let entries: { lit: string; runtime: string } | undefined;
  let primary: ReturnType<typeof bootstrap> | undefined;
  let standalone: ReturnType<typeof bootstrap> | undefined;
  const composition: Plugin = {
    name: "prism3d-release-elements",
    config: (_, { command }) =>
      command === "build" ? { build: { rolldownOptions: { external: ["@prism3d/shared/runtime"] } } } : undefined,
    configureServer(server) {
      const apps = releaseApps(releases[selection]);
      serveAppBuilds(server, apps);
      const fsUrl = (path: string) => encodeURI(posix.join(server.config.base, "/@fs/", path.split(sep).join("/")));
      primary = bootstrap(
        releaseDocument(apps, { lit: fsUrl(sharedEntries.lit), runtime: fsUrl(sharedEntries.runtime) }),
      );
    },
    buildStart() {
      if (this.environment.mode !== "build") return;
      apps = releaseApps(releases[selection]);
      entries = {
        lit: this.emitFile({ type: "chunk", id: sharedEntries.lit, name: "prism3d-lit", preserveSignature: "strict" }),
        runtime: this.emitFile({
          type: "chunk",
          id: sharedEntries.runtime,
          name: "prism3d-runtime",
          preserveSignature: "strict",
        }),
      };
    },
    generateBundle: {
      // Vite's HTML output needs the final names of the shared entries.
      order: "pre",
      handler() {
        if (!entries) throw new Error("Prism3D shared entries were not emitted");
        for (const { fileName, path } of localPublications(surface, apps)) {
          this.emitFile({ type: "asset", fileName, source: readFileSync(path) });
        }
        const shared = {
          lit: posix.join(surface, "..", this.getFileName(entries.lit)),
          runtime: posix.join(surface, "..", this.getFileName(entries.runtime)),
        };
        primary = bootstrap(releaseDocument(apps, shared));
        if (surface === "/filament/assets/") {
          const standaloneApps = apps.filter(({ manifest }) => releases.filament.some((id) => id === manifest.id));
          standalone = bootstrap(releaseDocument(standaloneApps, shared));
        }
      },
    },
    transformIndexHtml: {
      order: "post",
      handler(html) {
        if (!primary) throw new Error("Prism3D release document was not assembled");
        const scripts = primary.join("\n");
        return html.replace("<head>", () => `<head>\n${scripts}`);
      },
    },
  };
  const standaloneOutput: Plugin = {
    name: "prism3d-standalone-document",
    generateBundle: {
      order: "post",
      handler(_options, bundle) {
        if (!standalone || !primary) return;
        const index = bundle["index.html"];
        if (index?.type !== "asset" || typeof index.source !== "string") throw new Error("Missing Filament document");
        const [importMap, manifest] = primary;
        const [standaloneMap, standaloneManifest] = standalone;
        // Vite can move the import map next to the first module; replace the two scripts independently.
        if (!index.source.includes(importMap) || !index.source.includes(manifest)) {
          throw new Error("Missing Filament document bootstrap");
        }
        this.emitFile({
          type: "asset",
          fileName: "standalone.html",
          source: index.source.replace(importMap, () => standaloneMap).replace(manifest, () => standaloneManifest),
        });
      },
    },
  };
  return [composition, standaloneOutput];
}

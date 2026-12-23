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

type Bootstrap = ReturnType<typeof bootstrap>;

function substituteBootstrap(html: string, built: Bootstrap, selected: Bootstrap) {
  const [importMap, manifest] = built;
  const [selectedMap, selectedManifest] = selected;
  // Vite can move the import map next to the first module.
  if (!html.includes(importMap) || !html.includes(manifest)) throw new Error("Missing release document bootstrap");
  return html.replace(importMap, () => selectedMap).replace(manifest, () => selectedManifest);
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
  let standaloneFilament: ReturnType<typeof releaseApps> | undefined;
  let entries: { lit: string; runtime: string } | undefined;
  let primary: Bootstrap | undefined;
  const variants = new Map<string, Bootstrap>();
  const settingsSurface = selection === "projects" ? "/projects/assets/" : "/assets/";
  const composition: Plugin = {
    name: "prism3d-release-elements",
    config: (_, { command }) =>
      command === "build"
        ? {
            build: {
              rolldownOptions: {
                external: (name, importer) =>
                  name === "@prism3d/shared/runtime" || (name === "lit" && importer !== sharedEntries.lit),
              },
            },
          }
        : undefined,
    configureServer(server) {
      const apps = releaseApps(releases[selection], settingsSurface);
      serveAppBuilds(server, apps);
      const fsUrl = (path: string) => encodeURI(posix.join(server.config.base, "/@fs/", path.split(sep).join("/")));
      primary = bootstrap(
        releaseDocument(apps, { lit: fsUrl(sharedEntries.lit), runtime: fsUrl(sharedEntries.runtime) }),
      );
    },
    buildStart() {
      if (this.environment.mode !== "build") return;
      apps = releaseApps(selection === "workshop" ? releases.withWorkflow : releases[selection], settingsSurface);
      if (surface === "/filament/assets/") standaloneFilament = releaseApps(releases.filament, surface);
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
        for (const { fileName, path } of localPublications(surface, standaloneFilament ?? apps)) {
          this.emitFile({ type: "asset", fileName, source: readFileSync(path) });
        }
        const shared = {
          lit: posix.join(surface, "..", this.getFileName(entries.lit)),
          runtime: posix.join(surface, "..", this.getFileName(entries.runtime)),
        };
        const select = (installed: readonly string[]) =>
          bootstrap(
            releaseDocument(
              apps.filter(({ manifest }) => installed.includes(manifest.id)),
              shared,
            ),
          );
        primary = select(releases[selection]);
        if (selection === "printersOnly") {
          variants.set("without-projects.html", primary);
        } else if (selection === "workshop") {
          variants.set("with-workflow.html", select(releases.withWorkflow));
          if (surface !== "/projects/assets/") {
            variants.set("without-projects.html", select(releases.withoutProjects));
          }
        }
        if (standaloneFilament) {
          variants.set("standalone.html", bootstrap(releaseDocument(standaloneFilament, shared)));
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
  const releaseVariants: Plugin = {
    name: "prism3d-release-documents",
    generateBundle: {
      order: "post",
      handler(_options, bundle) {
        if (!variants.size || !primary) return;
        const index = bundle["index.html"];
        if (index?.type !== "asset" || typeof index.source !== "string") throw new Error("Missing release document");
        for (const [fileName, scripts] of variants) {
          this.emitFile({ type: "asset", fileName, source: substituteBootstrap(index.source, primary, scripts) });
        }
      },
    },
  };
  return [composition, releaseVariants];
}

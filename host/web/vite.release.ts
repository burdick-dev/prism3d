import { readdirSync, readFileSync } from "node:fs";
import { extname, join, posix, relative, resolve, sep } from "node:path";
import type { HtmlTagDescriptor, Plugin, ViteDevServer } from "vite";
import { readAppBuild } from "./app-build.ts";
import { releaseDocument } from "./release-document.ts";

type AssetSurface = "/assets/" | "/filament/assets/";
interface ReleaseApp {
  readonly id: string;
  readonly surface: AssetSurface;
}

export const printers = { id: "printers", surface: "/assets/" } satisfies ReleaseApp;
export const filament = { id: "filament", surface: "/filament/assets/" } satisfies ReleaseApp;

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

function appBuilds(installed: readonly ReleaseApp[]) {
  return installed.map(({ id, surface }) => {
    const folder = `apps/${id}/`;
    return { ...readAppBuild(id), surface, folder, base: `${surface}${folder}` };
  });
}

function jsonScript(attrs: Record<string, string>, data: unknown): HtmlTagDescriptor {
  return {
    tag: "script",
    attrs,
    children: JSON.stringify(data).replaceAll("<", "\\u003c"),
    injectTo: "head-prepend",
  };
}

const mime = new Map([
  [".js", "text/javascript"],
  [".mjs", "text/javascript"],
  [".css", "text/css"],
  [".wasm", "application/wasm"],
]);

function serveAppBuilds(server: ViteDevServer, apps: ReturnType<typeof appBuilds>) {
  // Serve the published app files unchanged. Vite must not rewrite their bare imports.
  const files = new Map(
    apps.flatMap(({ artifacts, base }) =>
      appFiles(artifacts).map(({ file, path }) => [encodeURI(`${base}${file}`), path]),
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

/** Temporary React document composition for #552. The release shell will own this in #553. */
export function releaseElements(surface: AssetSurface, installed: readonly ReleaseApp[]): Plugin {
  let apps: ReturnType<typeof appBuilds> = [];
  let entries: { lit: string; runtime: string } | undefined;
  let document: ReturnType<typeof releaseDocument> | undefined;
  return {
    name: "prism3d-release-elements",
    config: (_, { command }) =>
      command === "build" ? { build: { rolldownOptions: { external: ["@prism3d/shared/runtime"] } } } : undefined,
    configureServer(server) {
      const apps = appBuilds(installed);
      serveAppBuilds(server, apps);
      const fsUrl = (path: string) => encodeURI(posix.join(server.config.base, "/@fs/", path.split(sep).join("/")));
      document = releaseDocument(apps, { lit: fsUrl(sharedEntries.lit), runtime: fsUrl(sharedEntries.runtime) });
    },
    buildStart() {
      if (this.environment.mode !== "build") return;
      apps = appBuilds(installed);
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
        for (const app of apps) {
          if (surface === app.surface) {
            for (const { file, path } of appFiles(app.artifacts)) {
              this.emitFile({ type: "asset", fileName: `assets/${app.folder}${file}`, source: readFileSync(path) });
            }
          }
        }
        document = releaseDocument(apps, {
          lit: posix.join(surface, "..", this.getFileName(entries.lit)),
          runtime: posix.join(surface, "..", this.getFileName(entries.runtime)),
        });
      },
    },
    transformIndexHtml: {
      order: "post",
      handler() {
        if (!document) throw new Error("Prism3D release document was not assembled");
        return [
          jsonScript({ type: "importmap" }, document.importMap),
          jsonScript({ type: "application/json", id: "prism3d-placements" }, document.placements),
        ];
      },
    },
  };
}

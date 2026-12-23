import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { ModuleKind, ScriptTarget, transpileModule } from "typescript";
import { readAppBuild } from "../host/web/app-build";
import { releaseDocument } from "../host/web/release-document";

const printersBase = "/built/printers/";
const sharedBase = "/shared/";
const loaderPath = "/fixture/element-loader.js";

const mime: Readonly<Record<string, string>> = {
  css: "text/css",
  js: "text/javascript",
  woff2: "font/woff2",
};

function assets(root: string, base: string) {
  return readdirSync(root, { recursive: true, encoding: "utf8", withFileTypes: true }).flatMap((file) => {
    const absolute = join(file.parentPath, file.name);
    const mimeType = mime[file.name.split(".").at(-1) ?? ""];
    if (!file.isFile() || !mimeType) return [];
    const path =
      base +
      absolute
        .slice(root.length + 1)
        .split("\\")
        .join("/");
    return [[path, { contents: () => readFileSync(absolute), mimeType }]] as const;
  });
}

export function builtFixture() {
  const { artifacts, manifest: printers } = readAppBuild("printers");
  const route = printers.routes.find(({ path }) => path === "/");
  if (!route || "legacy" in route) throw new Error("Build Printers with its published workshop route first");
  const sharedDist = resolve(import.meta.dirname, "../host/web/dist");
  const shared = { lit: `${sharedBase}lit.js`, runtime: `${sharedBase}runtime.js` };
  const { importMap, manifest } = releaseDocument([{ manifest: printers, base: printersBase }], shared);
  const files = new Map([...assets(artifacts, printersBase), ...assets(sharedDist, sharedBase)]);
  for (const path of Object.values(shared)) {
    if (!files.has(path)) throw new Error(`Missing ${path}. Build @prism3d/host with PRISM3D_BARE_APP=printers`);
  }
  const loader = resolve(import.meta.dirname, "../shared/web/src/element-loader.ts");
  const { outputText } = transpileModule(readFileSync(loader, "utf8"), {
    compilerOptions: { module: ModuleKind.ESNext, target: ScriptTarget.ES2022 },
  });
  files.set(loaderPath, { contents: () => Buffer.from(outputText), mimeType: "text/javascript" });
  // Reuse the host's built tokens and fonts, but do not load its HTML or layout code.
  const styles = [...files.keys()].filter((path) => path.startsWith(`${sharedBase}assets/`) && path.endsWith(".css"));
  const bindings = JSON.stringify(manifest.apps);
  const tag = JSON.stringify(route.element);
  const html = `<!doctype html><html lang="en"><head>
    <meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
    <title>Printers bare host</title>
    ${styles.map((path) => `<link rel="stylesheet" href="${path}">`).join("")}
    <script type="importmap">${JSON.stringify(importMap)}</script>
    </head><body><main id="outlet"></main>
    <script type="module">
      import { elementLoader } from ${JSON.stringify(loaderPath)};
      import { installRuntime, readAccess } from "@prism3d/shared/runtime";
      const apps = ${bindings};
      const load = elementLoader();
      const runtime = installRuntime(document, {
        installed: [{ id: "host", apiBase: "/api/" }, ...apps],
        // The release transport adapts the runtime's directory root to the
        // existing printers collection endpoint. Keep the same HTTP path here.
        fetch: (path, init) => fetch(path === "/api/printers/" ? "/api/printers" : path, init),
        placeElement(owner, tag) {
          const publication = apps.find((app) => app.id === owner)?.elements.find((item) => item.tag === tag);
          if (!publication) throw new Error("No built publication for " + tag);
          return load(publication);
        }
      });
      const outlet = document.getElementById("outlet");
      try {
        const session = await readAccess("", new AbortController().signal);
        if (!("access" in session)) throw new Error("No fixture access");
        runtime.setSession({ epoch: 1, access: session.access });
        outlet.append(await runtime.place("printers", ${tag}));
      } catch (error) {
        outlet.setAttribute("role", "alert");
        outlet.textContent = "Could not load Printers from its built publication.";
        console.error(error);
      }
    </script></body></html>`;
  return { files, html };
}

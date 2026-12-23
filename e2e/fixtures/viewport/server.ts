import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { build } from "vite";
import { releaseDocument } from "../../../host/web/release-document";
import { elementApp } from "../../../shared/web/app.config";
import { readPublishedApp } from "../../../shared/web/src/manifest";

const scratch = mkdtempSync(join(tmpdir(), "prism3d-viewport-"));
const sharedAssets = resolve(import.meta.dirname, "../../../host/web/dist");
const paths = ["/plate", "/project"] as const;
type FixturePath = (typeof paths)[number];

async function publish(id: string, job: string, path?: FixturePath) {
  const tag = `${id}-${job}`;
  const root = join(import.meta.dirname, "apps", id, "web");
  const outDir = join(scratch, id);
  const options = elementApp(root, {
    id,
    routes: path ? [{ path, element: tag }] : [],
    sidebar: [],
    settingsSections: [],
    elements: [{ tag }],
    uses: path ? ["proof"] : [],
  });
  await build({ ...options, configFile: false, build: { ...options.build, outDir, emptyOutDir: false } });
  const built: unknown = await Bun.file(join(outDir, "manifest.json")).json();
  return { manifest: readPublishedApp(built), base: `/built/${id}/`, outDir };
}

function doc(app: Awaited<ReturnType<typeof publish>>, proof: Awaited<ReturnType<typeof publish>>) {
  const { importMap, placements } = releaseDocument([app, proof], {
    lit: "/shared/lit.js",
    runtime: "/shared/runtime.js",
  });
  return new Response(
    `<!doctype html><html lang="en"><head>
    <meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
    <title>Local viewport proof</title>
    <script type="importmap">${JSON.stringify(importMap)}</script></head><body>
    <script type="module">
      import { installRuntime } from "@prism3d/shared/runtime";
      import { mountFixture } from "/fixture/document.js";
      await mountFixture(installRuntime, ${JSON.stringify(placements)}, ${JSON.stringify(app.manifest.id)});
    </script></body></html>`,
    { headers: { "Content-Type": "text/html; charset=utf-8" } },
  );
}

async function start() {
  const proof = await publish("proof", "viewport");
  const apps = await Promise.all(paths.map((path) => publish(`${path.slice(1)}-fixture`, "layout", path)));
  const outDir = join(scratch, "fixture");
  await build({
    root: import.meta.dirname,
    base: "./",
    configFile: false,
    build: {
      outDir,
      emptyOutDir: false,
      lib: { entry: join(import.meta.dirname, "document.ts"), formats: ["es"], fileName: () => "document.js" },
    },
  });
  const files = new Map<string, string>();
  const glob = new Bun.Glob("**/*");
  for (const [base, root] of [
    ...[proof, ...apps].map((app) => [app.base, app.outDir] as const),
    ["/fixture/", outDir],
    ["/shared/", sharedAssets],
  ] as const) {
    for await (const file of glob.scan(root)) files.set(`${base}${file}`, join(root, file));
  }
  const pages = new Map(apps.flatMap((app) => app.manifest.routes.map(({ path }) => [path, app] as const)));
  Bun.serve({
    hostname: "127.0.0.1",
    port: 4176,
    fetch(request) {
      const path = new URL(request.url).pathname;
      const app = pages.get(path);
      if (app) return doc(app, proof);
      const asset = files.get(path);
      return asset ? new Response(Bun.file(asset)) : new Response(null, { status: 404 });
    },
  });
}

function clean() {
  rmSync(scratch, { recursive: true, force: true });
}

process.on("exit", clean);
for (const signal of ["SIGINT", "SIGTERM"] as const) process.on(signal, () => process.exit(0));
await start();

import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { build } from "vite";
import { releaseDocument } from "../../host/web/release-document";
import { networkFixture } from "./network-fixture";
import { type AppOwner, isAppOwner, type PublicationKind, publishOwner, publishStandIn } from "./publications";
import { browserOrigin, ownerApiOrigin } from "./settings";

const ownerOrigin = ownerApiOrigin();
const scratch = mkdtempSync(join(tmpdir(), "prism3d-contracts-"));
const files = new Map<string, string>();
const builds = new Map<string, ReturnType<typeof publishOwner>>();
const fixtures = new Map<string, ReturnType<typeof networkFixture>>();

function indexAssets(base: string, directory: string) {
  for (const file of new Bun.Glob("**/*").scanSync(directory)) files.set(`${base}${file}`, join(directory, file));
}

function publication(id: AppOwner | "settings", kind: PublicationKind) {
  const key = `${kind}-${id}`;
  const built = builds.get(key);
  if (built) return built;
  const directory = join(scratch, key);
  const build = kind === "owner" || id === "settings" ? publishOwner(id, directory) : publishStandIn(id, directory);
  const next = build.then((result) => {
    indexAssets(result.base, result.artifacts);
    return result;
  });
  builds.set(key, next);
  return next;
}

async function documentResponse(
  owner: AppOwner,
  kind: PublicationKind,
  prefix: string,
  settings: boolean,
  upstream: boolean,
) {
  const apps = await Promise.all([publication(owner, kind), ...(settings ? [publication("settings", "owner")] : [])]);
  const { importMap, manifest } = releaseDocument(apps, { lit: "/assets/lit.js", runtime: "/assets/runtime.js" });
  return new Response(
    `<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Publication conformance</title>
    <script type="importmap">${JSON.stringify(importMap)}</script></head><body>
    <script type="module">
      import * as runtime from "@prism3d/shared/runtime";
      import { prepareDocument } from "/assets/document.js";
      await prepareDocument(runtime, ${JSON.stringify(manifest)}, ${JSON.stringify(prefix)}, ${upstream}, ${settings});
    </script></body></html>`,
    { headers: { "Content-Type": "text/html; charset=utf-8" } },
  );
}

async function forwardRead(request: Request, path: string) {
  if (!ownerOrigin || request.method !== "GET") return new Response(null, { status: 405 });
  const headers = new Headers();
  for (const name of ["accept", "cookie", "x-filament-if-profile"]) {
    const value = request.headers.get(name);
    if (value) headers.set(name, value);
  }
  // Return the streaming body as-is, so real Filament notices arrive over Chromium's native EventSource.
  const reply = await fetch(new URL(path, ownerOrigin), { headers, redirect: "manual", signal: request.signal });
  const contentType = reply.headers.get("content-type");
  return new Response(reply.body, {
    status: reply.status,
    headers: { ...(contentType ? { "Content-Type": contentType } : {}), "Cache-Control": "no-store" },
  });
}

function isOwnerRead(owner: AppOwner, path: string) {
  if (path === "/api/session/permissions") return true;
  if (owner === "printers") return path === "/api/printers" || path === "/api/printers/events";
  return path === "/api/filament/events" || /^\/api\/filament\/spools\/[A-Z0-9]+$/.test(path);
}

function serveNetworkFixture(request: Request, prefix: string, path: string) {
  let fixture = fixtures.get(prefix);
  if (!fixture) {
    fixture = networkFixture();
    fixtures.set(prefix, fixture);
  }
  return fixture(request, path);
}

async function fetchFixture(request: Request) {
  const url = new URL(request.url);
  if (url.pathname === "/health") return new Response("ready");
  const asset = files.get(url.pathname);
  if (asset) return new Response(Bun.file(asset));
  const [, owner, kind, testId, ...api] = url.pathname.split("/");
  if (!isAppOwner(owner) || (kind !== "owner" && kind !== "stand-in") || !testId) {
    return new Response(null, { status: 404 });
  }
  const prefix = `/${owner}/${kind}/${testId}`;
  if (api[0] === "contributions") {
    const settingsPrefix = `${prefix}/contributions`;
    if (api.length === 2 && api[1] === "settings") return documentResponse(owner, kind, settingsPrefix, true, false);
    return serveNetworkFixture(request, settingsPrefix, `/${api.slice(1).join("/")}`.replace(/\/$/, ""));
  }
  const upstream = kind === "owner" && owner !== "projects" && ownerOrigin !== undefined;
  if (api.length === 0) return documentResponse(owner, kind, prefix, false, upstream);
  const path = `/${api.join("/")}`.replace(/\/$/, "");
  if (upstream) {
    if (isOwnerRead(owner, path)) return forwardRead(request, path);
    return new Response(null, { status: 404 });
  }
  return serveNetworkFixture(request, prefix, path);
}

await build({
  configFile: false,
  build: {
    outDir: join(scratch, "shared"),
    emptyOutDir: false,
    rolldownOptions: {
      input: {
        lit: resolve(import.meta.dirname, "../../host/web/lit.ts"),
        runtime: resolve(import.meta.dirname, "../../shared/web/src/runtime/index.ts"),
        document: resolve(import.meta.dirname, "document.ts"),
      },
      preserveEntrySignatures: "strict",
      output: { entryFileNames: "[name].js" },
    },
  },
});
indexAssets("/assets/", join(scratch, "shared"));

const server = Bun.serve({
  hostname: new URL(browserOrigin).hostname,
  port: Number(new URL(browserOrigin).port),
  idleTimeout: 0,
  fetch: fetchFixture,
});
for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.on(signal, () => {
    void server.stop(true);
    rmSync(scratch, { recursive: true, force: true });
    process.exit(0);
  });
}

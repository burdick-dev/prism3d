import { mkdtemp, readdir, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, relative, resolve, sep } from "node:path";
import type { Plugin } from "vite";
import { readAppBuild } from "../../host/web/app-build";
import { releaseDocument } from "../../host/web/release-document";
import { releaseManifestId } from "../../host/web/src/release-manifest";
import { publishStandIn } from "../contracts/publications";
import type { browserApp } from "./selection";

export function isolatedPublications(owner: ReturnType<typeof browserApp>): Plugin {
  const latest = readAppBuild(owner);
  const owned = { ...latest, base: `/published/owner/${owner}/` };
  const root = resolve(import.meta.dirname, "../..");
  const shared = {
    lit: fsUrl("host/web/lit.ts"),
    runtime: fsUrl("shared/web/src/runtime/index.ts"),
  };
  const assets = new Map<string, string>();
  let standIn: Awaited<ReturnType<typeof publishStandIn>> | undefined;

  function fsUrl(file: string) {
    return encodeURI(`/@fs/${resolve(root, file).split(sep).join("/")}`);
  }

  async function index({ artifacts, base }: typeof owned) {
    for (const file of await readdir(artifacts, { withFileTypes: true, recursive: true })) {
      if (!file.isFile() || file.name === "manifest.json") continue;
      const path = join(file.parentPath, file.name);
      const asset = relative(artifacts, path).split(sep).join("/");
      assets.set(encodeURI(`${base}${asset}`), path);
    }
  }

  return {
    name: "prism3d-test-installed-publications",
    async configureServer(server) {
      if (owner === "printers") {
        const scratch = await mkdtemp(join(tmpdir(), "prism3d-stand-in-"));
        const cleanup = () => rm(scratch, { recursive: true, force: true });
        server.httpServer?.once("close", () => void cleanup());
        try {
          standIn = await publishStandIn("filament", scratch);
          await index(standIn);
        } catch (error) {
          await cleanup();
          throw error;
        }
      }
      await index(owned);
      server.middlewares.use(async (request, response, next) => {
        if (request.method !== "GET") return next();
        const asset = assets.get(request.url?.split("?")[0] ?? "");
        if (!asset) return next();
        try {
          response.setHeader("Content-Type", asset.endsWith(".css") ? "text/css" : "text/javascript");
          response.end(await readFile(asset));
        } catch (error) {
          next(error);
        }
      });
    },
    transformIndexHtml: {
      order: "post",
      handler(_, { originalUrl }) {
        const url = new URL(originalUrl ?? "/", "http://localhost");
        const apps = standIn && url.searchParams.get("filament") === "stand-in" ? [owned, standIn] : [owned];
        const { importMap, manifest } = releaseDocument(apps, shared);
        const route = matchedRoute(owned.manifest.routes, url.pathname);
        return [
          {
            tag: "script",
            attrs: { type: "importmap" },
            children: JSON.stringify(importMap),
            injectTo: "head-prepend",
          },
          {
            tag: "script",
            attrs: { type: "application/json", id: releaseManifestId },
            children: JSON.stringify(manifest),
            injectTo: "head-prepend",
          },
          {
            tag: "script",
            attrs: { type: "application/json", id: "isolated-route" },
            children: JSON.stringify({ owner, tag: route?.element }).replaceAll("<", "\\u003c"),
            injectTo: "head-prepend",
          },
        ];
      },
    },
  };
}

function matchedRoute(routes: ReturnType<typeof readAppBuild>["manifest"]["routes"], pathname: string) {
  const path = pathname.replace(/\/$/, "") || "/";
  return routes
    .filter((route) => "element" in route)
    .find(
      ({ path: route }) => route === path || new RegExp(`^${route.replace(/\{[a-z0-9_-]+\}/g, "[^/]+")}$`).test(path),
    );
}

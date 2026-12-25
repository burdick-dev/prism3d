import { readFileSync, statSync } from "node:fs";
import { extname, resolve } from "node:path";
import { helpIndexFile, helpPageFile } from "../../shared/web/src/help/publication.ts";
import { isAppId, readAppManifest, readPublishedApp } from "../../shared/web/src/manifest.ts";

const mime = new Map([
  [".js", "text/javascript"],
  [".mjs", "text/javascript"],
  [".css", "text/css"],
  [".wasm", "application/wasm"],
  [".json", "application/json"],
  [".html", "text/html; charset=utf-8"],
  [".png", "image/png"],
  [".jpg", "image/jpeg"],
  [".webp", "image/webp"],
  [".svg", "image/svg+xml"],
]);

export function publicationType(path: string) {
  return mime.get(extname(path).toLowerCase()) ?? "application/octet-stream";
}

function appDirectory(id: string) {
  if (!isAppId(id)) throw new Error(`Invalid app ID: ${id}`);
  return resolve(import.meta.dirname, "../../apps", id, "web");
}

function readManifest(id: string, path: string) {
  const published: unknown = JSON.parse(readFileSync(path, "utf8"));
  const manifest = readPublishedApp(published);
  if (manifest.id !== id) throw new Error(`Expected manifest for app ${id}, found ${manifest.id}`);
  return manifest;
}

export function readReleaseApp(id: string) {
  const declared: unknown = JSON.parse(readFileSync(resolve(appDirectory(id), "manifest.json"), "utf8"));
  const manifest = readAppManifest(declared);
  if (manifest.id !== id) throw new Error(`Expected manifest for app ${id}, found ${manifest.id}`);
  if (manifest.elements.length) return readAppBuild(id);
  return { manifest: { ...manifest, elements: [] }, artifacts: null };
}

export function readAppBuild(id: string) {
  const artifacts = resolve(appDirectory(id), "dist");
  const path = resolve(artifacts, "manifest.json");
  if (!statSync(path, { throwIfNoEntry: false })?.isFile()) {
    throw new Error(`Missing ${path}; run bun run --cwd apps/${id}/web build from the repository root`);
  }
  const manifest = readManifest(id, path);
  const assets = manifest.elements.flatMap(({ script, stylesheet }) => [script, stylesheet]);
  if (manifest.help?.length) {
    assets.push(helpIndexFile, ...manifest.help.map(helpPageFile));
  }
  for (const asset of assets) {
    if (!statSync(resolve(artifacts, asset), { throwIfNoEntry: false })?.isFile()) {
      throw new Error(`Missing published asset for ${id}: ${asset}`);
    }
  }
  return { artifacts, manifest };
}

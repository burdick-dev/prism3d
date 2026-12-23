import { readFileSync, statSync } from "node:fs";
import { resolve } from "node:path";
import { isAppId, readPublishedApp } from "../../shared/web/src/manifest.ts";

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

export function readLegacyManifest(id: string) {
  const manifest = readManifest(id, resolve(appDirectory(id), "manifest.json"));
  if (manifest.elements.length) throw new Error(`Release needs the built manifest for ${id}`);
  return manifest;
}

export function readAppBuild(id: string) {
  const artifacts = resolve(appDirectory(id), "dist");
  const path = resolve(artifacts, "manifest.json");
  if (!statSync(path, { throwIfNoEntry: false })?.isFile()) {
    throw new Error(`Missing ${path}; run bun run --cwd apps/${id}/web build from the repository root`);
  }
  const manifest = readManifest(id, path);
  for (const { script, stylesheet } of manifest.elements) {
    for (const asset of [script, stylesheet]) {
      if (!statSync(resolve(artifacts, asset), { throwIfNoEntry: false })?.isFile()) {
        throw new Error(`Missing published asset for ${id}: ${asset}`);
      }
    }
  }
  return { artifacts, manifest };
}

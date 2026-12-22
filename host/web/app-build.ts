import { readFileSync, statSync } from "node:fs";
import { resolve } from "node:path";
import { isAppId, readPublishedApp } from "../../shared/web/src/manifest.ts";

export function readAppBuild(id: string) {
  if (!isAppId(id)) throw new Error(`Invalid app ID: ${id}`);
  const artifacts = resolve(import.meta.dirname, "../../apps", id, "web/dist");
  const path = resolve(artifacts, "manifest.json");
  if (!statSync(path, { throwIfNoEntry: false })?.isFile()) {
    throw new Error(`Missing ${path}; run bun run --cwd apps/${id}/web build from the repository root`);
  }
  const published: unknown = JSON.parse(readFileSync(path, "utf8"));
  const manifest = readPublishedApp(published);
  if (manifest.id !== id) throw new Error(`Expected manifest for app ${id}, found ${manifest.id}`);
  for (const { script, stylesheet } of manifest.elements) {
    for (const asset of [script, stylesheet]) {
      if (!statSync(resolve(artifacts, asset), { throwIfNoEntry: false })?.isFile()) {
        throw new Error(`Missing published asset for ${id}: ${asset}`);
      }
    }
  }
  return { artifacts, manifest };
}

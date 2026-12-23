import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { build } from "vite";
import { elementApp } from "../../shared/web/app.config";
import { readPublishedApp } from "../../shared/web/src/manifest";

export const contractOwners = ["filament", "printers", "projects"] as const;
export type AppOwner = (typeof contractOwners)[number];
export type PublicationKind = "owner" | "stand-in";

const repository = resolve(import.meta.dirname, "../..");

export function isAppOwner(id: string | undefined): id is AppOwner {
  return contractOwners.some((owner) => owner === id);
}

async function readBuild(id: AppOwner | "settings", kind: PublicationKind, artifacts: string) {
  const manifest = readPublishedApp(JSON.parse(await readFile(resolve(artifacts, "manifest.json"), "utf8")));
  if (manifest.id !== id) throw new Error(`Expected ${id} publication, got ${manifest.id}`);
  return { artifacts, base: `/published/${kind}/${id}/`, manifest };
}

export async function publishStandIn(id: AppOwner, artifacts: string) {
  const root = resolve(import.meta.dirname, "stand-ins", id, "web");
  const source: unknown = JSON.parse(await readFile(resolve(root, "manifest.json"), "utf8"));
  const config = elementApp(root, source);
  await build({ ...config, configFile: false, build: { ...config.build, outDir: artifacts, emptyOutDir: false } });
  return readBuild(id, "stand-in", artifacts);
}

export async function publishOwner(id: AppOwner | "settings", artifacts: string) {
  const root = resolve(repository, "apps", id, "web");
  await build({
    root,
    configFile: resolve(root, "vite.config.ts"),
    build: { outDir: artifacts, emptyOutDir: false },
  });
  return readBuild(id, "owner", artifacts);
}

import { expect, test } from "bun:test";
import { existsSync, readFileSync, statSync } from "node:fs";
import { resolve } from "node:path";
import { type Document, Window } from "happy-dom";
import { readAppBuild } from "../host/web/app-build.ts";
import type { releaseDocument } from "../host/web/release-document.ts";
import { releaseManifestId } from "../host/web/src/release-manifest.ts";

type ReleaseDocument = ReturnType<typeof releaseDocument>;

function readBootstrap(html: Document) {
  const resources = html.querySelectorAll('script[type="importmap"],script[type="module"],link[rel="modulepreload"]');
  const first = resources.item(0);
  expect(first?.getAttribute("type")).toBe("importmap");
  expect(html.querySelectorAll('script[type="importmap"]')).toHaveLength(1);
  const importMap: ReleaseDocument["importMap"] = JSON.parse(first?.textContent ?? "");
  const manifest: ReleaseDocument["manifest"] = JSON.parse(html.getElementById(releaseManifestId)?.textContent ?? "");
  const entry = html.querySelector('script[type="module"][src]')?.getAttribute("src");
  if (!entry?.trim()) throw new Error("Release document has no module entry");
  return { importMap, manifest, entry };
}

async function readDocument(output: string, mount = "/", entry = "index.html") {
  const root = resolve(import.meta.dirname, output);
  const window = new Window({
    settings: { disableJavaScriptEvaluation: true, handleDisabledFileLoadingAsSuccess: true },
  });
  try {
    const html = new window.DOMParser().parseFromString(readFileSync(resolve(root, entry), "utf8"), "text/html");
    const bootstrap = readBootstrap(html);
    const origin = "https://prism3d.example";
    const module = new URL(bootstrap.entry, origin);
    expect(module.origin).toBe(origin);
    expect(module.pathname.slice(0, mount.length)).toBe(mount);
    const file = resolve(root, module.pathname.slice(mount.length));
    expect(statSync(file, { throwIfNoEntry: false })?.isFile()).toBe(true);
    return { root, ...bootstrap };
  } finally {
    await window.close();
  }
}

test("Workshop and Filament use the owning publications; each document can load all its local assets", async () => {
  const workshop = await readDocument("dist");
  const filament = await readDocument("dist-filament", "/filament/");
  expect(workshop.manifest.apps.map(({ id }) => id)).toEqual(["printers", "filament", "projects", "settings"]);
  expect(filament.manifest).toEqual(workshop.manifest);
  for (const [document, mount] of [
    [workshop, "/"],
    [filament, "/filament/"],
  ] as const) {
    for (const name of ["lit", "@prism3d/shared/runtime"]) {
      const url = document.importMap.imports[name];
      expect(url?.slice(0, mount.length + "assets/".length)).toBe(`${mount}assets/`);
      expect(existsSync(resolve(document.root, url?.slice(mount.length) ?? "missing"))).toBe(true);
    }
  }
  for (const [app, document, other, mount] of [
    ["printers", workshop, filament, "/"],
    ["filament", filament, workshop, "/filament/"],
  ] as const) {
    const { artifacts, manifest } = readAppBuild(app);
    const [element] = manifest.elements;
    if (!element) throw new Error(`Missing ${app} publication`);
    const output = `assets/apps/${app}/`;
    expect(document.importMap.imports[element.module]).toBe(`${mount}${output}${element.script}`);
    expect(
      document.manifest.apps.find(({ id }) => id === app)?.elements.find(({ tag }) => tag === element.tag)?.stylesheet,
    ).toBe(`${mount}${output}${element.stylesheet}`);
    for (const asset of [element.script, element.stylesheet]) {
      expect(readFileSync(resolve(document.root, output, asset))).toEqual(readFileSync(resolve(artifacts, asset)));
    }
    expect(existsSync(resolve(other.root, output))).toBe(false);
  }
  expect(workshop.importMap.imports["@prism3d/filament/spool"]).toBe(
    filament.importMap.imports["@prism3d/filament/spool"],
  );
});

test("standalone Filament shares its inventory entry and omits unrelated apps and publications", async () => {
  const standalone = await readDocument("dist-filament", "/filament/", "standalone.html");
  const bundle = await readDocument("dist-filament", "/filament/");
  expect(standalone.manifest.apps.map(({ id }) => id)).toEqual(["filament", "settings"]);
  expect(standalone.manifest.apps.flatMap(({ sidebar }) => sidebar.map(({ path }) => path))).toEqual([
    "/filament",
    "/settings",
  ]);
  expect(Object.keys(standalone.importMap.imports)).toEqual([
    "lit",
    "@prism3d/shared/runtime",
    "@prism3d/filament/spool",
  ]);
  expect(standalone.entry).toBe(bundle.entry);
});

test("bundled Projects uses the same release manifest as the workshop", async () => {
  const projects = await readDocument("dist-projects", "/projects/");
  const workshop = await readDocument("dist");
  expect(projects.manifest).toEqual(workshop.manifest);
});

test("the reduced Workshop and its Filament pages list only apps in the deployment", async () => {
  const workshop = await readDocument("dist", "/", "without-projects.html");
  const filament = await readDocument("dist-filament", "/filament/", "without-projects.html");
  expect(workshop.manifest.apps.map(({ id }) => id)).toEqual(["printers", "filament", "settings"]);
  expect(filament.manifest).toEqual(workshop.manifest);
});

test("standalone Projects retains its Library and Workspace destinations without other workshop apps", async () => {
  const { manifest, importMap } = await readDocument("dist-projects-standalone", "/projects/");
  expect(manifest.apps.map(({ id }) => id)).toEqual(["projects", "settings"]);
  expect(manifest.apps.flatMap(({ sidebar }) => sidebar.map(({ path }) => path))).toEqual([
    "/library",
    "/workspace",
    "/settings",
  ]);
  expect(Object.keys(importMap.imports)).toEqual(["lit", "@prism3d/shared/runtime"]);
});

test("the alternate Workshop artifact has no Filament registration or assets", async () => {
  const { root, importMap, manifest } = await readDocument("../host/web/dist/printers-only");
  expect(manifest.apps.map(({ id }) => id)).toEqual(["printers", "settings"]);
  expect(manifest.apps.flatMap(({ elements }) => elements.map(({ tag }) => tag))).toEqual(["printers-card"]);
  expect(Object.keys(importMap.imports)).toEqual(["lit", "@prism3d/shared/runtime", "@prism3d/printers/card"]);
  expect(existsSync(resolve(root, "assets/apps/filament"))).toBe(false);
});

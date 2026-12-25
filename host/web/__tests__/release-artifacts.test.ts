import { expect, test } from "bun:test";
import { existsSync, readFileSync, statSync } from "node:fs";
import { resolve } from "node:path";
import { type Document, Window } from "happy-dom";
import { isHelpIndex } from "../../../shared/web/src/help/publication.ts";
import { readAppBuild } from "../app-build.ts";
import type { releaseDocument } from "../release-document.ts";
import { releaseManifestId } from "../src/release-manifest.ts";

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
  const root = resolve(import.meta.dirname, "../dist-release", output);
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

type BuiltDocument = Awaited<ReturnType<typeof readDocument>>;

function expectOwnerAssets(document: BuiltDocument, owner: string, mount: string) {
  const { artifacts, manifest } = readAppBuild(owner);
  const output = `assets/apps/${owner}/`;
  const app = document.manifest.apps.find(({ id }) => id === owner);
  expect(app?.settingsSections).toEqual(manifest.settingsSections);
  expect(app?.help?.index).toBe(`${mount}${output}help/index.json`);
  const index: unknown = JSON.parse(readFileSync(resolve(document.root, output, "help/index.json"), "utf8"));
  if (!app?.help || !isHelpIndex(index, app.help.ids)) throw new Error(`Invalid help index for ${owner}`);
  expect(app.help.ids).toEqual(manifest.help ?? []);
  expect(index.length).toBeGreaterThan(0);
  for (const { id, title, text } of index) {
    expect(title.trim().length).toBeGreaterThan(0);
    expect(text.trim().length).toBeGreaterThan(0);
    const file = `help/${id}/index.html`;
    expect(readFileSync(resolve(document.root, output, file))).toEqual(readFileSync(resolve(artifacts, file)));
  }
  for (const element of manifest.elements) {
    expect(document.importMap.imports[element.module]).toBe(`${mount}${output}${element.script}`);
    expect(app?.elements.find(({ tag }) => tag === element.tag)?.stylesheet).toBe(
      `${mount}${output}${element.stylesheet}`,
    );
    for (const asset of [element.script, element.stylesheet]) {
      expect(readFileSync(resolve(document.root, output, asset))).toEqual(readFileSync(resolve(artifacts, asset)));
    }
  }
}

test("Workshop and Filament use the owning publications; each document can load all its local assets", async () => {
  const workshop = await readDocument("workshop");
  const filament = await readDocument("filament", "/filament/");
  const projects = await readDocument("projects", "/projects/");
  expect(workshop.manifest.apps.map(({ id }) => id)).toEqual(["printers", "filament", "projects", "help", "settings"]);
  expect(readAppBuild("help").manifest.routes).toEqual([
    { path: "/help", element: "help-page" },
    { path: "/help/{app}/{page}", element: "help-page" },
  ]);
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
  for (const [app, document, mount] of [
    ["printers", workshop, "/"],
    ["help", workshop, "/"],
    ["settings", workshop, "/"],
    ["filament", filament, "/filament/"],
    ["projects", projects, "/projects/"],
  ] as const) {
    expectOwnerAssets(document, app, mount);
  }
  expect(existsSync(resolve(filament.root, "assets/apps/printers"))).toBe(false);
  expect(existsSync(resolve(workshop.root, "assets/apps/filament"))).toBe(false);
  expect(workshop.importMap.imports["@prism3d/filament/spool"]).toBe(
    filament.importMap.imports["@prism3d/filament/spool"],
  );
});

test("standalone Filament shares its inventory entry and omits unrelated apps and publications", async () => {
  const standalone = await readDocument("filament", "/filament/", "standalone.html");
  const bundle = await readDocument("filament", "/filament/");
  expect(standalone.manifest.apps.map(({ id }) => id)).toEqual(["filament", "help", "settings"]);
  expect(standalone.manifest.apps.flatMap(({ sidebar }) => sidebar.map(({ path }) => path))).toEqual([
    "/filament",
    "/help",
    "/settings",
  ]);
  expect(Object.keys(standalone.importMap.imports)).toEqual([
    "lit",
    "@prism3d/shared/runtime",
    ...readAppBuild("filament").manifest.elements.map(({ module }) => module),
    "@prism3d/help/page",
    "@prism3d/help/panel",
    "@prism3d/settings/page",
  ]);
  expect(standalone.importMap.imports["@prism3d/filament/inventory"]).toBe(
    "/filament/assets/apps/filament/elements/filament-inventory.js",
  );
  expectOwnerAssets(standalone, "filament", "/filament/");
  expectOwnerAssets(standalone, "help", "/filament/");
  expectOwnerAssets(standalone, "settings", "/filament/");
  expect(standalone.entry).toBe(bundle.entry);
});

test("bundled Projects uses the same release manifest as the workshop", async () => {
  const projects = await readDocument("projects", "/projects/");
  const workshop = await readDocument("workshop");
  expect(projects.manifest).toEqual(workshop.manifest);
  const { manifest } = readAppBuild("projects");
  expect(manifest.routes.every((route) => "element" in route && route.element === "projects-page")).toBe(true);
  expect(manifest.routes.map(({ path }) => path)).toEqual(
    expect.arrayContaining([
      "/library/{id}",
      "/workspace/uploads/{id}",
      "/projects/library/{id}",
      "/projects/workspace",
    ]),
  );
});

test("only workflow-enabled documents map the same built Production publication", async () => {
  const workshop = await readDocument("workshop", "/", "with-workflow.html");
  const production = readAppBuild("production").manifest;
  expect(production.routes).toEqual([{ path: "/production", element: "production-page" }]);
  expectOwnerAssets(workshop, "production", "/");
  expect(workshop.manifest.apps.map(({ id }) => id)).toEqual([
    "printers",
    "filament",
    "projects",
    "production",
    "help",
    "settings",
  ]);
  for (const [root, mount] of [
    ["workshop", "/"],
    ["filament", "/filament/"],
    ["projects", "/projects/"],
  ] as const) {
    const selected = await readDocument(root, mount, "with-workflow.html");
    const omitted = await readDocument(root, mount);
    expect(selected.manifest).toEqual(workshop.manifest);
    expect(selected.importMap.imports["@prism3d/production/page"]).toBe(
      "/assets/apps/production/elements/production-page.js",
    );
    expect(omitted.importMap.imports["@prism3d/production/page"]).toBeUndefined();
    expect(omitted.manifest.apps.some(({ id }) => id === "production")).toBe(false);
  }
});

test("the reduced Workshop and its Filament pages list only apps in the deployment", async () => {
  const workshop = await readDocument("workshop", "/", "without-projects.html");
  const filament = await readDocument("filament", "/filament/", "without-projects.html");
  expect(workshop.manifest.apps.map(({ id }) => id)).toEqual(["printers", "filament", "help", "settings"]);
  expect(filament.manifest).toEqual(workshop.manifest);
});

test("standalone Projects retains its Library and Workspace destinations without other workshop apps", async () => {
  const standalone = await readDocument("projects-standalone", "/projects/");
  const { manifest, importMap } = standalone;
  expect(manifest.apps.map(({ id }) => id)).toEqual(["projects", "help", "settings"]);
  expect(manifest.apps.flatMap(({ sidebar }) => sidebar.map(({ path }) => path))).toEqual([
    "/library",
    "/workspace",
    "/help",
    "/settings",
  ]);
  expect(Object.keys(importMap.imports)).toEqual([
    "lit",
    "@prism3d/shared/runtime",
    "@prism3d/projects/page",
    "@prism3d/projects/library",
    "@prism3d/projects/discover",
    "@prism3d/projects/import-project",
    "@prism3d/projects/project-detail",
    "@prism3d/projects/my-designs",
    "@prism3d/projects/print-uploads",
    "@prism3d/projects/settings",
    "@prism3d/projects/connected-account",
    "@prism3d/help/page",
    "@prism3d/help/panel",
    "@prism3d/settings/page",
  ]);
  expectOwnerAssets(standalone, "projects", "/projects/");
  expectOwnerAssets(standalone, "help", "/projects/");
  expectOwnerAssets(standalone, "settings", "/projects/");
});

test("the alternate Workshop artifact has no Filament registration or assets", async () => {
  const workshop = await readDocument("printers-only");
  const { root, importMap, manifest } = workshop;
  expect(manifest.apps.map(({ id }) => id)).toEqual(["printers", "help", "settings"]);
  const { manifest: printers } = readAppBuild("printers");
  expect(printers.routes).toEqual([
    { path: "/", element: "printers-workshop" },
    { path: "/timelapses", element: "printers-timelapses" },
    { path: "/plate-check/{id}", element: "printers-plate-check" },
    { path: "/overlay", element: "printers-overlay" },
  ]);
  expect(Object.keys(importMap.imports)).toEqual([
    "lit",
    "@prism3d/shared/runtime",
    ...printers.elements.map(({ module }) => module),
    "@prism3d/help/page",
    "@prism3d/help/panel",
    "@prism3d/settings/page",
  ]);
  expectOwnerAssets(workshop, "printers", "/");
  expectOwnerAssets(workshop, "help", "/");
  expectOwnerAssets(workshop, "settings", "/");
  expect(existsSync(resolve(root, "assets/apps/filament"))).toBe(false);
});

import { expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { type Document, Window } from "happy-dom";
import { readAppBuild } from "../host/web/app-build.ts";
import type { releaseDocument } from "../host/web/release-document.ts";

type ReleaseDocument = ReturnType<typeof releaseDocument>;

function readBootstrap(html: Document) {
  const resources = html.querySelectorAll('script[type="importmap"],script[type="module"],link[rel="modulepreload"]');
  const first = resources.item(0);
  expect(first?.getAttribute("type")).toBe("importmap");
  expect(html.querySelectorAll('script[type="importmap"]')).toHaveLength(1);
  const importMap: ReleaseDocument["importMap"] = JSON.parse(first?.textContent ?? "");
  const placements: ReleaseDocument["placements"] = JSON.parse(
    html.getElementById("prism3d-placements")?.textContent ?? "",
  );
  return { importMap, placements };
}

async function readDocument(output: string) {
  const root = resolve(import.meta.dirname, output);
  const window = new Window({
    settings: { disableJavaScriptEvaluation: true, handleDisabledFileLoadingAsSuccess: true },
  });
  try {
    const html = new window.DOMParser().parseFromString(readFileSync(resolve(root, "index.html"), "utf8"), "text/html");
    return { root, ...readBootstrap(html) };
  } finally {
    await window.close();
  }
}

test("Workshop and Filament use the owning publications; each document can load all its local assets", async () => {
  const workshop = await readDocument("dist");
  const filament = await readDocument("dist-filament");
  expect(workshop.placements.installed.map(({ id }) => id)).toEqual(["printers", "filament"]);
  expect(filament.placements.installed.map(({ id }) => id)).toEqual(["filament"]);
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
    expect(document.placements.elements.find(({ tag }) => tag === element.tag)?.stylesheet).toBe(
      `${mount}${output}${element.stylesheet}`,
    );
    for (const asset of [element.script, element.stylesheet]) {
      expect(readFileSync(resolve(document.root, output, asset))).toEqual(readFileSync(resolve(artifacts, asset)));
    }
    expect(existsSync(resolve(other.root, output))).toBe(false);
  }
  expect(workshop.importMap.imports["@prism3d/filament/spool"]).toBe(
    filament.importMap.imports["@prism3d/filament/spool"],
  );
});

test("the alternate Workshop artifact has no Filament registration or assets", async () => {
  const { root, importMap, placements } = await readDocument("../host/web/dist/printers-only");
  expect(placements.installed.map(({ id }) => id)).toEqual(["printers"]);
  expect(placements.elements.map(({ tag }) => tag)).toEqual(["printers-card"]);
  expect(Object.keys(importMap.imports)).toEqual(["lit", "@prism3d/shared/runtime", "@prism3d/printers/card"]);
  expect(existsSync(resolve(root, "assets/apps/filament"))).toBe(false);
});

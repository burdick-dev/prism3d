import { expect, test } from "bun:test";
import type { PublishedApp } from "../../shared/web/src/manifest.ts";
import { releaseDocument } from "./release-document.ts";

const shared = { lit: "/assets/lit.js", runtime: "/assets/runtime.js" };
const printers: PublishedApp = {
  id: "printers",
  elements: [
    {
      tag: "printers-card",
      module: "@prism3d/printers/card",
      script: "elements/printers-card.js",
      stylesheet: "elements/card.css",
    },
  ],
  routes: [{ path: "/", legacy: true }],
  sidebar: [{ path: "/", label: "Printers" }],
  settingsSections: [],
  uses: ["filament"],
};
const filament: PublishedApp = {
  id: "filament",
  help: ["filament.places", "filament.find-spool"],
  elements: [
    {
      tag: "filament-spool",
      module: "@prism3d/filament/spool",
      script: "elements/filament-spool.js",
      stylesheet: "elements/spool.css",
    },
  ],
  routes: [{ path: "/filament", legacy: true }],
  sidebar: [{ path: "/filament", label: "Filament" }],
  settingsSections: [],
  uses: [],
};
const workshopApp = { manifest: printers, base: "/assets/apps/printers/" };

test("Workshop registers both owners with their own asset surfaces and one set of shared modules", () => {
  const document = releaseDocument(
    [workshopApp, { manifest: filament, base: "/filament/assets/apps/filament/" }],
    shared,
  );
  expect(document).toEqual({
    importMap: {
      imports: {
        lit: "/assets/lit.js",
        "@prism3d/shared/runtime": "/assets/runtime.js",
        "@prism3d/printers/card": "/assets/apps/printers/elements/printers-card.js",
        "@prism3d/filament/spool": "/filament/assets/apps/filament/elements/filament-spool.js",
      },
    },
    manifest: {
      apps: [
        {
          id: "printers",
          apiBase: "/api/printers/",
          sidebar: [{ path: "/", label: "Printers" }],
          settingsSections: [],
          elements: [
            {
              tag: "printers-card",
              module: "@prism3d/printers/card",
              stylesheet: "/assets/apps/printers/elements/card.css",
            },
          ],
        },
        {
          id: "filament",
          apiBase: "/api/filament/",
          help: {
            label: "Filament",
            index: "/filament/assets/apps/filament/help/index.json",
            ids: ["filament.places", "filament.find-spool"],
          },
          sidebar: [{ path: "/filament", label: "Filament" }],
          settingsSections: [],
          elements: [
            {
              tag: "filament-spool",
              module: "@prism3d/filament/spool",
              stylesheet: "/filament/assets/apps/filament/elements/spool.css",
            },
          ],
        },
      ],
    },
  });
});

test("Printers-only omits the Filament registration even when Printers declares it as an optional dependency", () => {
  const document = releaseDocument([workshopApp], shared);
  expect(document.manifest.apps.map(({ id }) => id)).toEqual(["printers"]);
  expect(document.manifest.apps.flatMap(({ elements }) => elements.map(({ tag }) => tag))).toEqual(["printers-card"]);
  expect(Object.keys(document.importMap.imports)).toEqual(["lit", "@prism3d/shared/runtime", "@prism3d/printers/card"]);
});

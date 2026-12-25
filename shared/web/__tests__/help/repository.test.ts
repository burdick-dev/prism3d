import { expect, test } from "bun:test";
import { checkHelp } from "../../src/help/repository.ts";
import { appManifest, page, repository } from "./fixtures.ts";

const manifest = (id: string, help: readonly string[]) => JSON.stringify({ ...appManifest(id), help });

const filament = (help: readonly string[], pages: Readonly<Record<string, string>>) =>
  repository({ "apps/filament/web/manifest.json": manifest("filament", help), ...pages });

const places = "apps/filament/help/places.md";

test("a repository with no help pages passes", () => {
  expect(checkHelp(filament([], {}))).toEqual([]);
});

test("pages that link to each other across apps, with sections and images, pass", () => {
  const root = repository({
    "apps/filament/web/manifest.json": manifest("filament", ["filament.places"]),
    [places]: page(
      "filament.places",
      '[Add](help:printers.connect#by-address)\n\n![A shelf](images/shelf.png "A shelf.")\n',
    ),
    "apps/filament/help/images/shelf.png": "png",
    "apps/printers/web/manifest.json": manifest("printers", ["printers.connect"]),
    "apps/printers/help/setup/connect.md": page("printers.connect", "## By address\n"),
  });
  expect(checkHelp(root)).toEqual([]);
});

test("a page's own problems name its file and line", () => {
  const root = filament(["filament.places"], { [places]: page("filament.places", "<b>x</b>\n") });
  expect(checkHelp(root)).toContainEqual({ code: "not-allowed", node: "html", file: places, line: 5 });
});

test("a link to a page or section that does not exist is reported", () => {
  const root = filament(["filament.places"], {
    [places]: page("filament.places", "[a](help:printers.connect)\n\n[b](help:filament.places#gone)\n"),
  });
  expect(checkHelp(root)).toEqual([
    { code: "missing-page", file: places, line: 5, id: "printers.connect" },
    { code: "missing-section", file: places, line: 7, id: "filament.places#gone" },
  ]);
});

test("a setting's named help page and heading must exist even without a link in the docs", () => {
  const file = "apps/filament/web/manifest.json";
  const root = repository({
    [file]: JSON.stringify({
      ...appManifest("filament"),
      help: ["filament.places"],
      settingsHelp: {
        places: "filament.places",
        rack: "filament.places#rack",
        missing: "filament.absent",
        renamed: "filament.places#gone",
      },
    }),
    [places]: page("filament.places", "## Rack"),
  });
  expect(checkHelp(root)).toEqual([
    { code: "missing-page", file, line: 1, id: "filament.absent" },
    { code: "missing-section", file, line: 1, id: "filament.places#gone" },
  ]);
});

test("a manifest and its pages must list each other", () => {
  const root = filament(["filament.gone"], { [places]: page("filament.places") });
  expect(checkHelp(root)).toEqual([
    { code: "unlisted", file: places, id: "filament.places" },
    { code: "listed-without-page", file: "apps/filament/web/manifest.json", id: "filament.gone" },
  ]);
});

test("two pages cannot share a help ID", () => {
  const root = filament(["filament.places"], {
    "apps/filament/help/a.md": page("filament.places"),
    "apps/filament/help/b.md": page("filament.places"),
  });
  expect(checkHelp(root).map(({ code }) => code)).toEqual(["duplicate-id"]);
});

test("a page's ID must belong to the app that holds it", () => {
  const root = filament([], { [places]: page("printers.places") });
  expect(checkHelp(root)).toEqual([{ code: "other-app", file: places, id: "printers.places" }]);
});

test("an image a page shows must be in its folder", () => {
  const root = filament(["filament.places"], {
    [places]: page("filament.places", '![A shelf](images/shelf.png "A shelf.")\n'),
  });
  expect(checkHelp(root)).toEqual([{ code: "missing-image", file: places, image: "images/shelf.png" }]);
});

test("a folder is not an image", () => {
  const root = filament(["filament.places"], {
    [places]: page("filament.places", '![A shelf](images/shelf.png "A shelf.")\n'),
    "apps/filament/help/images/shelf.png/inside.txt": "x",
  });
  expect(checkHelp(root)).toEqual([{ code: "missing-image", file: places, image: "images/shelf.png" }]);
});

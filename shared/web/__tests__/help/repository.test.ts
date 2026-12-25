import { afterEach, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { checkHelp } from "../../src/help/repository.ts";

const roots: string[] = [];
afterEach(() => {
  for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true });
});

function repository(files: Readonly<Record<string, string>>) {
  const root = mkdtempSync(join(tmpdir(), "help-check-"));
  roots.push(root);
  mkdirSync(join(root, "apps"));
  for (const [name, content] of Object.entries(files)) {
    mkdirSync(dirname(join(root, name)), { recursive: true });
    writeFileSync(join(root, name), content);
  }
  return root;
}

const page = (id: string, body = "Body.\n") => `---\nid: ${id}\ntitle: A page\n---\n${body}`;

const manifest = (id: string, help: readonly string[]) =>
  JSON.stringify({
    id,
    routes: [{ path: `/${id}`, element: `${id}-page` }],
    sidebar: [],
    settingsSections: [],
    elements: [{ tag: `${id}-page` }],
    uses: [],
    help,
  });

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

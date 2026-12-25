import { expect, test } from "bun:test";
import { mkdirSync, readFileSync, realpathSync, symlinkSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "vite";
import { elementApp } from "../../app.config.ts";
import { type AppManifest, readPublishedApp } from "../../src/manifest.ts";
import { appManifest, page, repository } from "./fixtures.ts";

const manifest = appManifest("fixture");
const entry = 'import "./page.css"; export class element extends HTMLElement {}';

function app(files: Readonly<Record<string, string | Uint8Array>>) {
  const root = repository({
    "apps/fixture/web/src/elements/page/page.ts": entry,
    "apps/fixture/web/src/elements/page/page.css": "fixture-page { display: block; }",
    ...files,
  });
  return realpathSync(join(root, "apps/fixture"));
}

async function publish(folder: string, declaration: AppManifest) {
  const root = join(folder, "web");
  const result = await build({ ...elementApp(root, declaration), configFile: false, logLevel: "silent" });
  const outputs = (Array.isArray(result) ? result : [result]).flatMap((bundle) => {
    if (!("output" in bundle)) throw new Error("Expected a Vite build, not a watcher");
    return bundle.output;
  });
  const dist = join(root, "dist");
  return {
    dist,
    files: outputs.map(({ fileName }) => fileName).sort(),
    modules: outputs
      .flatMap((output) => (output.type === "chunk" ? output.moduleIds : []))
      .map((id) => relative(root, id)),
    published: readPublishedApp(JSON.parse(readFileSync(join(dist, "manifest.json"), "utf8"))),
  };
}

const elementFiles = ["elements/fixture-page.css", "elements/fixture-page.js", "manifest.json"];

function fragment(dist: string, file: string) {
  const html = readFileSync(join(dist, file), "utf8");
  return new DOMParser().parseFromString(html, "text/html").body;
}

test("an app alone publishes ordered search data, fragments and only the images each page uses", async () => {
  const image = Buffer.from([0, 255, 127, 128]);
  const folder = app({
    "apps/fixture/help/alpha.md": page("fixture.last", "See [Setup](help:other.setup#start).", "More"),
    "apps/fixture/help/guides/moved.md": page(
      "fixture.first",
      '## Trays\n\nUse **one**.\n\n![Front](images/views/tray.png "Front")\n\n![Again](images/views/tray.png "Detail")',
      "Storage",
    ),
    "apps/fixture/help/guides/images/views/tray.png": image,
    "apps/fixture/help/guides/images/unused.png": "unused",
  });
  const help = ["fixture.first", "fixture.last"];
  const { dist, files, published, modules } = await publish(folder, { ...manifest, help });
  expect(published.help).toEqual(help);
  expect(files).toEqual(
    [
      ...elementFiles,
      "help/index.json",
      "help/fixture.first/index.html",
      "help/fixture.first/images/views/tray.png",
      "help/fixture.last/index.html",
    ].sort(),
  );
  expect(modules.sort()).toEqual(["src/elements/page/page.css", "src/elements/page/page.ts"]);
  expect(JSON.parse(readFileSync(join(dist, "help/index.json"), "utf8"))).toEqual([
    { id: "fixture.first", title: "Storage", text: "Trays Use one. Front Detail" },
    { id: "fixture.last", title: "More", text: "See Setup." },
  ]);
  const first = fragment(dist, "help/fixture.first/index.html");
  expect(first.querySelector("h2")?.id).toBe("trays");
  expect(first.querySelector("strong")?.textContent).toBe("one");
  expect(first.querySelector("figure img")?.getAttribute("src")).toBe("images/views/tray.png");
  expect(readFileSync(join(dist, "help/fixture.first/images/views/tray.png"))).toEqual(image);
  const link = fragment(dist, "help/fixture.last/index.html").querySelector("a");
  expect([link?.getAttribute("data-help"), link?.getAttribute("data-section"), link?.getAttribute("href")]).toEqual([
    "other.setup",
    "start",
    null,
  ]);
});

test("absent and empty help lists add nothing to an app without pages", async () => {
  const folder = app({});
  expect((await publish(folder, manifest)).files).toEqual(elementFiles);
  expect((await publish(folder, { ...manifest, help: [] })).files).toEqual(elementFiles);
});

test("the publisher refuses a browser chunk that includes the Markdown parser", async () => {
  const parser = fileURLToPath(import.meta.resolve("remark-parse"));
  const folder = app({
    "apps/fixture/web/src/elements/page/page.ts": `${entry}\nexport { default as markdown } from ${JSON.stringify(parser)};`,
  });
  await expect(publish(folder, manifest)).rejects.toMatchObject({
    errors: [{ plugin: "prism3d-publish-app", hook: "generateBundle" }],
  });
});

test("a renamed heading breaks the owning app build when a control still points to it", async () => {
  const folder = app({ "apps/fixture/help/page.md": page("fixture.first", "## New heading") });
  await expect(
    publish(folder, { ...manifest, help: ["fixture.first"], settingsHelp: { setting: "fixture.first#old-heading" } }),
  ).rejects.toMatchObject({
    errors: [{ problems: [{ code: "missing-section", file: "web/manifest.json", id: "fixture.first#old-heading" }] }],
  });
});

test("a listed page is required even when the app has no help folder", async () => {
  await expect(publish(app({}), { ...manifest, help: ["fixture.missing"] })).rejects.toMatchObject({
    errors: [{ problems: [{ code: "listed-without-page", id: "fixture.missing" }] }],
  });
});

test("omitting help from the manifest cannot hide unlisted pages", async () => {
  const folder = app({ "apps/fixture/help/orphan.md": page("fixture.orphan") });
  await expect(publish(folder, manifest)).rejects.toMatchObject({
    errors: [{ problems: [{ code: "unlisted", file: "help/orphan.md", id: "fixture.orphan" }] }],
  });
});

test("invalid content stops publication with the converter's diagnostics", async () => {
  const folder = app({ "apps/fixture/help/page.md": page("fixture.first", "<b>raw</b>") });
  await expect(publish(folder, { ...manifest, help: ["fixture.first"] })).rejects.toMatchObject({
    errors: [
      { problems: expect.arrayContaining([{ code: "not-allowed", node: "html", file: "help/page.md", line: 5 }]) },
    ],
  });
});

test("a standalone app checks links within its own pages", async () => {
  const folder = app({
    "apps/fixture/help/page.md": page("fixture.first", "[Next](help:fixture.gone) [Top](help:fixture.first#top)"),
  });
  await expect(publish(folder, { ...manifest, help: ["fixture.first"] })).rejects.toMatchObject({
    errors: [
      {
        problems: [
          { code: "missing-page", id: "fixture.gone", line: 5 },
          { code: "missing-section", id: "fixture.first#top", line: 5 },
        ],
      },
    ],
  });
});

test.each(["file", "dir"] as const)("an image cannot escape through a %s symlink", async (type) => {
  const folder = app({
    "apps/fixture/help/guide.md": page("fixture.first", '![View](images/tray.png "Tray")'),
    "outside/tray.png": "private",
  });
  if (type === "file") {
    mkdirSync(join(folder, "help/images"));
    symlinkSync(join(folder, "../../outside/tray.png"), join(folder, "help/images/tray.png"));
  } else {
    symlinkSync(join(folder, "../../outside"), join(folder, "help/images"), "dir");
  }
  await expect(publish(folder, { ...manifest, help: ["fixture.first"] })).rejects.toMatchObject({
    errors: [{ problems: [{ code: "missing-image", image: "images/tray.png" }] }],
  });
});

test.each(["file", "dir"] as const)("a %s symlink cannot supply Markdown from outside help", async (type) => {
  const folder = app({ "outside/page.md": page("fixture.first") });
  if (type === "file") {
    mkdirSync(join(folder, "help"));
    symlinkSync(join(folder, "../../outside/page.md"), join(folder, "help/page.md"));
  } else {
    symlinkSync(join(folder, "../../outside"), join(folder, "help"), "dir");
  }
  await expect(publish(folder, { ...manifest, help: ["fixture.first"] })).rejects.toMatchObject({
    errors: [{ problems: [{ code: "listed-without-page", id: "fixture.first" }] }],
  });
});

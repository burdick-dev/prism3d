import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { appManifest, page, repository } from "../../shared/web/__tests__/help/fixtures.ts";
import "../../shared/web/__tests__/setup.ts";
import { readDocs } from "../src/docs.ts";

function manifest(app: string, ...help: string[]) {
  return JSON.stringify({ ...appManifest(app), help, sidebar: [{ path: `/${app}`, label: app.toUpperCase() }] });
}

test("General leads, then release order, manifest order, and apps not in the full release", () => {
  const root = repository({
    "apps/help/web/manifest.json": manifest("help", "help.start"),
    "apps/help/help/start.md": page("help.start"),
    "apps/printers/web/manifest.json": manifest("printers", "printers.setup"),
    "apps/printers/help/setup.md": page("printers.setup"),
    "apps/filament/web/manifest.json": manifest("filament", "filament.new", "filament.edit"),
    "apps/filament/help/edit.md": page("filament.edit"),
    "apps/filament/help/folder/another-name.md": page("filament.new", "## Shelf", "Places"),
    "apps/extra/web/manifest.json": manifest("extra", "extra.test"),
    "apps/extra/help/test.md": page("extra.test"),
    "apps/settings/web/manifest.json": manifest("settings"),
  });
  const groups = readDocs(root);
  expect(groups.map(({ label }) => label)).toEqual(["General", "PRINTERS", "FILAMENT", "EXTRA"]);
  expect(groups[2]?.pages.map(({ href }) => href)).toEqual(["/docs/filament/new/", "/docs/filament/edit/"]);
  expect(groups[2]?.pages[0]).toMatchObject({
    title: "Places",
    sections: [{ depth: 2, title: "Shelf", anchor: "shelf" }],
  });
});

test("converter links get real addresses without interpreting examples in code", () => {
  const root = repository({
    "apps/help/web/manifest.json": manifest("help", "help.start"),
    "apps/help/help/start.md": page(
      "help.start",
      '[Printer](help:printers.add#setup "Title") [Video](site:tutorials/start#watch) [Site](https://example.com)\n\n`<a data-site="help">`',
    ),
  });
  const [group] = readDocs(root);
  const doc = new DOMParser().parseFromString(group?.pages[0]?.html ?? "", "text/html");
  expect(Array.from(doc.links, (link) => link.getAttribute("href"))).toEqual([
    "/docs/printers/add/#setup",
    "/tutorials/start/#watch",
    "https://example.com",
  ]);
  expect(doc.querySelector("code")?.textContent).toBe('<a data-site="help">');
});

test("section text stays part of the address, never additional markup", () => {
  const root = repository({
    "apps/help/web/manifest.json": manifest("help", "help.start"),
    "apps/help/help/start.md": page("help.start", "[Printer](help:printers.add#café&quot;&amp;more)"),
  });
  const [group] = readDocs(root);
  const doc = new DOMParser().parseFromString(group?.pages[0]?.html ?? "", "text/html");
  expect(doc.links[0]?.getAttribute("href")).toBe("/docs/printers/add/#caf%C3%A9%22%26more");
});

test("every published article has its own static route, section links, current page and adjacent navigation", () => {
  const groups = readDocs(join(import.meta.dirname, "../.."));
  const pages = groups.flatMap(({ pages }) => pages);
  expect(pages.length).toBeGreaterThan(1);
  for (const page of pages) {
    const file = join(import.meta.dirname, "../dist", page.href, "index.html");
    const template = document.createElement("template");
    template.innerHTML = readFileSync(file, "utf8");
    const doc = template.content;
    expect(doc.querySelector(".help-article h1")?.textContent).toBe(page.title);
    const links = Array.from(doc.querySelectorAll(".docs > .sections a"));
    const current = links.findIndex((link) => link.getAttribute("aria-current") === "page");
    expect(links[current]?.getAttribute("href")).toBe(page.href);
    expect(doc.querySelector("[rel=prev]")?.getAttribute("href")).toBe(links[current - 1]?.getAttribute("href"));
    expect(doc.querySelector("[rel=next]")?.getAttribute("href")).toBe(links[current + 1]?.getAttribute("href"));
    expect(Array.from(doc.querySelectorAll(".contents a"), (link) => link.getAttribute("href"))).toEqual(
      page.sections.map(({ anchor }) => `#${anchor}`),
    );
  }
});

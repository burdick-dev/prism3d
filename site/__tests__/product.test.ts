import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { repository } from "../../shared/web/__tests__/help/fixtures.ts";
import "../../shared/web/__tests__/setup.ts";

const site = join(import.meta.dirname, "..");
const install = "/docs/install/";

function page(directory: string, path = "/") {
  const template = document.createElement("template");
  template.innerHTML = readFileSync(join(directory, path, "index.html"), "utf8");
  return template.content;
}

function marked(product: DocumentFragment) {
  return Array.from(product.querySelectorAll("main .coming-soon"), (marker) => marker.closest("[id]")?.id);
}

function checkApps(product: DocumentFragment) {
  const cards = product.querySelectorAll(".apps article");
  expect(Array.from(cards, (card) => card.querySelector("h3")?.firstChild?.textContent?.trim())).toEqual([
    "Filament by Prism3D",
    "Printers by Prism3D",
    "Projects by Prism3D",
    "Prism3D",
  ]);
  expect(product.querySelector("#production")?.closest("article")?.id).toBe("prism3d");
}

test("the default product marks every job, app and installation without offering installation", () => {
  const directory = join(site, "dist");
  const product = page(directory);
  checkApps(product);
  expect(marked(product)).toEqual([
    "print",
    "slice",
    "model",
    "manage",
    "filament",
    "printers",
    "projects",
    "prism3d",
    "production",
    "install",
  ]);
  expect(product.querySelectorAll(`a[href="${install}"]`).length).toBe(0);
  expect(product.querySelector("main a")?.getAttribute("href")).toBe("/docs/");
  expect(product.querySelector("header a[href='/developers/']")).not.toBeNull();
  expect(marked(page(directory, install))).toEqual(["home-assistant"]);
});

test("the beta offers the site's install guide but keeps later features marked", () => {
  const directory = join(repository({}), "dist");
  const result = Bun.spawnSync(["node", "node_modules/astro/bin/astro.mjs", "build", "--outDir", directory], {
    cwd: site,
    env: { ...process.env, ASTRO_TELEMETRY_DISABLED: "1", PRISM3D_SITE_STAGE: "beta" },
  });
  expect(result.exitCode, result.stderr.toString()).toBe(0);
  const product = page(directory);
  checkApps(product);
  expect(marked(product)).toEqual(["slice", "model", "production"]);
  for (const area of ["header", "dialog", ".hero", "#install"]) {
    expect(product.querySelector(`${area} a[href="${install}"]`)).not.toBeNull();
  }
  expect(marked(page(directory, install))).toEqual(["home-assistant"]);
}, 60_000);

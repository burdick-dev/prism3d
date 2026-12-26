import { expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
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
  const directory =
    process.env["PRISM3D_SITE_STAGE"] === "beta" ? build({ PRISM3D_SITE_STAGE: "pre-beta" }) : join(site, "dist");
  const product = page(directory);
  checkApps(product);
  expect(marked(product)).toEqual([
    "print",
    "manage",
    "slice",
    "model",
    "filament",
    "printers",
    "projects",
    "prism3d",
    "production",
    "install",
  ]);
  expect(product.querySelectorAll(`a[href="${install}"]`).length).toBe(0);
  expect(product.querySelector("main a")?.getAttribute("href")).toBe("/docs/help/workshop/");
  expect(product.querySelector("header a[href='/developers/']")).not.toBeNull();
  expect(marked(page(directory, install))).toEqual(["home-assistant"]);
}, 60_000);

function build(env: Record<string, string>, expectedExitCode = 0) {
  const directory = join(repository({}), "dist");
  const result = Bun.spawnSync(["node", "node_modules/astro/bin/astro.mjs", "build", "--outDir", directory], {
    cwd: site,
    env: { ...process.env, ASTRO_TELEMETRY_DISABLED: "1", PRISM3D_SITE_VERSION: "", PRISM3D_SITE_GUIDES: "", ...env },
  });
  expect(result.exitCode, result.stderr.toString()).toBe(expectedExitCode);
  return directory;
}

test("the beta offers the site's install guide but keeps later features marked", () => {
  const directory = build({ PRISM3D_SITE_STAGE: "beta", CF_PAGES: "", PRISM3D_SITE_RELEASED: "true" });
  const product = page(directory);
  expect(product.querySelector(".preview-banner, footer time, footer code")).toBeNull();
  expect(existsSync(join(directory, "_headers"))).toBe(false);
  checkApps(product);
  expect(marked(product)).toEqual(["slice", "model", "printers", "production"]);
  for (const area of ["header", "dialog", ".hero", "#install"]) {
    expect(product.querySelector(`${area} a[href="${install}"]`)).not.toBeNull();
  }
  expect(marked(page(directory, install))).toEqual(["home-assistant"]);
}, 60_000);

test("a published site identifies its release and UTC build date across product, docs and developers", () => {
  const version = "v2026.12.0-alpha.1";
  const directory = build({ CF_PAGES: "", PRISM3D_SITE_VERSION: version });
  expect(existsSync(join(directory, "_headers"))).toBe(false);
  for (const path of ["/", "/docs/help/workshop/", "/developers/api/filament/listSpools/"]) {
    const content = page(directory, path);
    expect(content.querySelector(".preview-banner")).toBeNull();
    const identity = content.querySelector("footer [data-pagefind-ignore]");
    expect(identity?.querySelector("code")?.textContent).toBe(version);
    const date = identity?.querySelector("time")?.getAttribute("datetime") ?? "";
    expect(new Date(date).toISOString().slice(0, 10)).toBe(date);
  }
}, 60_000);

test("a Pages build cannot silently lose its preview identity", () => {
  const directory = build({ CF_PAGES: "1", CF_PAGES_COMMIT_SHA: "" }, 1);
  expect(existsSync(join(directory, "index.html"))).toBe(false);
}, 60_000);

for (const stage of ["pre-beta", "beta"]) {
  test(`the ${stage} Pages preview identifies the build without changing availability`, () => {
    const released = stage === "pre-beta";
    const directory = build({
      CF_PAGES: "1",
      CF_PAGES_COMMIT_SHA: `123abcd${"0".repeat(33)}`,
      PRISM3D_SITE_VERSION: "v2026.12.0-alpha.1",
      PRISM3D_SITE_STAGE: stage,
      PRISM3D_SITE_RELEASED: String(released),
    });
    expect(
      readFileSync(join(directory, "_headers"), "utf8")
        .trim()
        .split("\n")
        .map((line) => line.trim()),
    ).toEqual(["/*", "X-Robots-Tag: noindex"]);
    const product = page(directory);
    expect(product.querySelector('meta[name="robots"]')?.getAttribute("content")).toBe("noindex");
    expect(existsSync(join(directory, "sitemap.xml"))).toBe(false);
    expect(readFileSync(join(directory, "robots.txt"), "utf8").trim().split("\n")).toEqual([
      "User-agent: *",
      "Disallow: /",
    ]);
    expect(product.querySelector("header a[href='/docs/install/']") !== null).toBe(stage === "beta");
    const date = product.querySelector("footer time")?.getAttribute("datetime") ?? "";
    expect(new Date(date).toISOString().slice(0, 10)).toBe(date);
    for (const path of ["/", "/docs/help/workshop/", "/developers/api/filament/listSpools/"]) {
      const content = page(directory, path);
      const banner = content.querySelector(".preview-banner");
      expect(banner?.hasAttribute("data-pagefind-ignore")).toBe(true);
      expect(banner?.querySelector("a")?.getAttribute("href")).toBe(released ? "https://prism3d.app/" : undefined);
      expect(content.querySelector("footer code")?.textContent).toBe("123abcd");
      expect(content.querySelector("footer time")?.getAttribute("datetime")).toBe(date);
    }
  }, 60_000);
}

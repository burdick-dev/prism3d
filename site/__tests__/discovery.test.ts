import { expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import "../../shared/web/__tests__/setup.ts";

const dist = join(import.meta.dirname, "../dist");
const origin = "https://prism3d.app";

function documentAt(file: string) {
  const template = document.createElement("template");
  template.innerHTML = readFileSync(join(dist, file), "utf8");
  return template.content;
}

test("public sitemap lists canonical content, not redirects, search, errors or assets", () => {
  const sitemap = new DOMParser().parseFromString(readFileSync(join(dist, "sitemap.xml"), "utf8"), "application/xml");
  const urls = Array.from(sitemap.querySelectorAll("loc"), (node) => node.textContent);
  expect(new Set(urls).size).toBe(urls.length);
  for (const path of [
    "/",
    "/docs/first-workshop/",
    "/docs/install/printers/",
    "/developers/api/filament/listSpools/",
  ]) {
    expect(urls).toContain(origin + path);
  }
  for (const path of ["/docs/", "/docs/search/", "/404/", "/404.html"]) expect(urls).not.toContain(origin + path);
  for (const url of urls) {
    const page = documentAt(`${new URL(url).pathname}index.html`);
    expect(page.querySelector('link[rel="canonical"]')?.getAttribute("href")).toBe(url);
    expect(page.querySelector('meta[property="og:url"]')?.getAttribute("content")).toBe(url);
    expect(page.querySelector('meta[property="og:title"]')?.getAttribute("content")).toBe(
      page.querySelector("title")?.textContent,
    );
    const description = page.querySelector('meta[name="description"]')?.getAttribute("content");
    expect(description).toBeTruthy();
    expect(page.querySelector('meta[property="og:description"]')?.getAttribute("content")).toBe(description);
    const image = new URL(page.querySelector('meta[property="og:image"]')?.getAttribute("content") ?? "");
    expect(image.origin).toBe(origin);
    expect(existsSync(join(dist, image.pathname))).toBe(true);
  }
  expect(readFileSync(join(dist, "robots.txt"), "utf8").trim().split("\n")).toEqual([
    "User-agent: *",
    "Allow: /",
    `Sitemap: ${origin}/sitemap.xml`,
  ]);
});

test("the Pages fallback and search utility are not searchable articles", () => {
  for (const path of ["404.html", "docs/search/index.html"]) {
    const doc = documentAt(path);
    expect(doc.querySelector('meta[name="robots"]')?.getAttribute("content")).toBe("noindex");
    expect(doc.querySelector("[data-pagefind-body], link[rel=canonical]")).toBeNull();
    expect(doc.querySelector('main form[role="search"]')?.getAttribute("action")).toBe("/docs/search/");
  }
});

test("the first workshop guide connects setup, each app and backup without publishing package commands", () => {
  const guide = documentAt("docs/first-workshop/index.html");
  expect(Array.from(guide.querySelectorAll("article a"), (link) => link.getAttribute("href"))).toEqual([
    "/docs/install/",
    "/docs/install/filament/",
    "/docs/install/projects/",
    "/docs/install/printers/",
    "/docs/help/https-address/",
    "/docs/help/first-sign-in/",
    "/docs/printers/supported/",
    "/docs/printers/connect/",
    "/docs/filament/add-spool/",
    "/docs/projects/import/",
    "/docs/printers/monitor/",
    "/docs/help/backups/",
  ]);
  expect(guide.querySelector("article pre")).toBeNull();
  expect(guide.querySelector(".sections [aria-current]")?.getAttribute("href")).toBe("/docs/first-workshop/");
});

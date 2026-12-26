import { expect, test } from "bun:test";
import { cpSync, existsSync, readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { appManifest, page, repository } from "../../shared/web/__tests__/help/fixtures.ts";
import "../../shared/web/__tests__/setup.ts";
import { copyCode } from "../src/copy.ts";
import guideData from "./fixtures/guides.json";

// Each failure/recovery test starts two complete Astro builds, possibly on a cold CI runner.
const BUILD_PAIR_TIMEOUT_MS = 60_000;

function build(root: string, env: Record<string, string> = {}) {
  return Bun.spawnSync(["node", "node_modules/astro/bin/astro.mjs", "build"], {
    cwd: root,
    env: { ...process.env, ASTRO_TELEMETRY_DISABLED: "1", PRISM3D_SITE_GUIDES: "", ...env },
  });
}

function guideFixtures(app: string, ...slugs: string[]) {
  const help = slugs.map((slug) => `${app}.${slug}`);
  return {
    [`apps/${app}/web/manifest.json`]: JSON.stringify({ ...appManifest(app), help }),
    ...Object.fromEntries(slugs.map((slug) => [`apps/${app}/help/${slug}.md`, page(`${app}.${slug}`)])),
  };
}

function siteFixture(files: Readonly<Record<string, string | Uint8Array>>) {
  const root = repository({
    ...guideFixtures("help", "troubleshooting", "https-address", "first-sign-in", "backups"),
    ...guideFixtures("printers", "supported", "connect", "monitor", "print-history", "cameras-view"),
    ...guideFixtures("filament", "add-spool", "labels", "places"),
    ...guideFixtures("projects", "import", "revisions", "my-designs"),
    ...files,
  });
  const source = join(import.meta.dirname, "..");
  const site = join(root, "site");
  cpSync(join(source, "src"), join(site, "src"), { recursive: true });
  cpSync(join(source, "astro.config.ts"), join(site, "astro.config.ts"));
  symlinkSync(join(source, "node_modules"), join(site, "node_modules"));
  for (const folder of ["shared", "host", "node_modules"]) symlinkSync(join(source, "..", folder), join(root, folder));
  const api = "apps/filament/service/api";
  for (const file of ["v1.yaml", "spoolman/spoolman.yaml"])
    cpSync(join(source, "..", api, file), join(root, api, file));
  return site;
}

test(
  "a Filament release retains the Workshop guide and cannot expose absent distributions or mixed downloads",
  () => {
    const site = siteFixture({});
    const path = join(site, "../guides.json");
    const {
      tag,
      guides: { workshop, filament },
    } = guideData;
    const env = { PRISM3D_SITE_GUIDES: path, PRISM3D_SITE_STAGE: "beta", PRISM3D_SITE_VERSION: tag, CF_PAGES: "" };
    writeFileSync(
      path,
      JSON.stringify({ ...guideData, guides: { workshop, filament: { ...filament, start: workshop.start } } }),
    );
    expect(build(site, env).exitCode).toBe(1);
    writeFileSync(path, JSON.stringify(guideData));
    const result = build(site, env);
    expect(result.exitCode, result.stderr.toString()).toBe(0);
    function page(slug: string) {
      const template = document.createElement("template");
      template.innerHTML = readFileSync(join(site, "dist/docs/install", slug, "index.html"), "utf8");
      return template.content;
    }
    for (const [slug, guide] of [
      ["", workshop],
      ["filament", filament],
    ] as const) {
      const html = page(slug);
      expect(html.querySelector("footer code")?.textContent).toBe(tag);
      expect(Array.from(html.querySelectorAll("article pre code"), (block) => block.textContent)).toEqual([
        guide.compose,
        guide.start,
        guide.helm,
      ]);
      expect(html.querySelectorAll("article figure button")).toHaveLength(3);
      expect(html.querySelectorAll("article a[href*='github.com']")).toHaveLength(0);
      expect(html.querySelector("#home-assistant .coming-soon")).not.toBeNull();
    }
    for (const slug of ["printers", "projects"]) expect(page(slug).querySelector("article pre")).toBeNull();
  },
  BUILD_PAIR_TIMEOUT_MS,
);

test(
  "Astro refuses an unresolved nested schema and renders the corrected contract on the operation",
  () => {
    const site = siteFixture({});
    const path = join(site, "../apps/filament/service/api/spoolman/spoolman.yaml");
    const source = readFileSync(path, "utf8");
    writeFileSync(path, source.replace("#/components/schemas/Spool", "#/components/schemas/MissingSpool"));
    expect(build(site).exitCode).toBe(1);
    writeFileSync(path, source.replace("remaining_weight: 803", "remaining_weight: 712"));
    const result = build(site);
    expect(result.exitCode, result.stderr.toString()).toBe(0);
    const template = document.createElement("template");
    template.innerHTML = readFileSync(join(site, "dist/developers/api/spoolman/findSpools/index.html"), "utf8");
    const response = template.content.querySelector('#response-200 pre[aria-label="200 example · application/json"]');
    expect(JSON.parse(response?.textContent ?? "null")).toMatchObject([{ remaining_weight: 712 }]);
  },
  BUILD_PAIR_TIMEOUT_MS,
);

test(
  "Astro can inline SVG styles through the patched selector dependencies",
  () => {
    // SVG optimization loads SVGO lazily, so a site with only a favicon URL won't exercise it.
    const root = repository({
      "astro.config.mjs": `import { defineConfig, svgoOptimizer } from "astro/config";
        export default defineConfig({ experimental: { svgOptimizer: svgoOptimizer({ plugins: ["inlineStyles"] }) } });`,
      "src/pages/index.astro": `---
import Icon from "../icon.svg";
---
<Icon />`,
      "src/icon.svg": `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
        <style>g > .label { fill: red }</style>
        <g><circle class="label" r="3"/><circle r="2"/></g>
      </svg>`,
    });
    symlinkSync(join(import.meta.dirname, "../node_modules"), join(root, "node_modules"));
    const result = build(root);
    expect(result.exitCode, result.stderr.toString()).toBe(0);
    const template = document.createElement("template");
    template.innerHTML = readFileSync(join(root, "dist/index.html"), "utf8");
    expect(Array.from(template.content.querySelectorAll("circle"), (circle) => circle.style.fill)).toEqual(["red", ""]);
  },
  BUILD_PAIR_TIMEOUT_MS,
);

test(
  "Astro rejects a missing site section and publishes only images referenced by the permanent ID",
  () => {
    const image = new Uint8Array([0x89, 0x50, 0x4e, 0x47]);
    const site = siteFixture({
      "apps/help/web/manifest.json": JSON.stringify({
        ...appManifest("help"),
        help: ["help.start", "help.troubleshooting", "help.https-address", "help.first-sign-in", "help.backups"],
      }),
      "apps/help/help/moved/page.md": page(
        "help.start",
        '![Spool](images/spool.png "Spool")\n\n[Video](site:video#play)',
      ),
      "apps/help/help/moved/images/spool.png": image,
      "apps/help/help/moved/images/other.png": image,
      "site/src/pages/video.astro": "<h1>Video</h1>",
    });
    expect(build(site).exitCode).toBe(1);
    writeFileSync(join(site, "src/pages/video.astro"), '<h1 id="play">Video</h1>');
    const result = build(site);
    expect(result.exitCode, result.stderr.toString()).toBe(0);
    const images = join(site, "dist/docs/help/start/images");
    expect(new Uint8Array(readFileSync(join(images, "spool.png")))).toEqual(image);
    expect(existsSync(join(images, "other.png"))).toBe(false);
    // The Docs destination follows the first General article, even when its source file moves.
    const output = join(site, "dist");
    const home = "/docs/help/start/";
    const alias = document.createElement("template");
    alias.innerHTML = readFileSync(join(output, "docs/index.html"), "utf8");
    expect(alias.content.querySelector('meta[http-equiv="refresh"]')?.getAttribute("content")).toBe(`0;url=${home}`);
    const redirects = readFileSync(join(output, "_redirects"), "utf8").trim().split("\n");
    expect(redirects.map((rule) => rule.split(/\s+/))).toEqual([
      ["/docs", home, "302"],
      ["/docs/", home, "302"],
    ]);
    const product = document.createElement("template");
    product.innerHTML = readFileSync(join(output, "index.html"), "utf8");
    for (const area of ["header", "dialog", ".hero", "footer"]) {
      expect(product.content.querySelector(`${area} a[href="${home}"]`)).not.toBeNull();
    }
  },
  BUILD_PAIR_TIMEOUT_MS,
);

test(
  "the release page refuses alpha material and renders a date and literal changes for a curated entry",
  () => {
    const site = siteFixture({});
    const file = join(site, "src/release-notes.json");
    const content = { date: "2000-01-01", changes: ["A & B", "<example>"] };
    writeFileSync(file, JSON.stringify([{ ...content, tag: "fixture-alpha" }]));
    expect(build(site).exitCode).toBe(1);
    writeFileSync(file, JSON.stringify([{ ...content, tag: "fixture" }]));
    const result = build(site);
    expect(result.exitCode, result.stderr.toString()).toBe(0);
    const template = document.createElement("template");
    template.innerHTML = readFileSync(join(site, "dist/docs/release-notes/index.html"), "utf8");
    const article = template.content.querySelector("article[data-pagefind-body]");
    expect(article?.querySelector("[role=note]")).toBeNull();
    expect(article?.querySelector("h2")?.textContent).toBe(content.date);
    expect(article?.querySelector("h2 time")?.getAttribute("datetime")).toBe(content.date);
    expect(Array.from(article?.querySelectorAll("li") ?? [], (li) => li.textContent)).toEqual(content.changes);
  },
  BUILD_PAIR_TIMEOUT_MS,
);

test(
  "a missing phone capture blocks the product build until the real screenshot is restored",
  () => {
    const source = join(import.meta.dirname, "..");
    const root = repository({
      "src/components/ProductScreen.astro": readFileSync(join(source, "src/components/ProductScreen.astro")),
      "src/pages/index.astro": `---
import ProductScreen from "../components/ProductScreen.astro";
---
<ProductScreen screen="printers" />`,
    });
    symlinkSync(join(source, "node_modules"), join(root, "node_modules"));
    const assets = "src/assets/product";
    const missing = "printers-phone-dark.png";
    cpSync(join(source, assets), join(root, assets), { recursive: true, filter: (path) => !path.endsWith(missing) });
    expect(build(root).exitCode).toBe(1);
    cpSync(join(source, assets, missing), join(root, assets, missing));
    const result = build(root);
    expect(result.exitCode, result.stderr.toString()).toBe(0);
  },
  BUILD_PAIR_TIMEOUT_MS,
);

test(
  "a missing release include fails Astro; both restored files appear as literal, copyable text",
  () => {
    const compose = 'name: "fixture & <example>"\n';
    const commands = "printf '%s' '<fixture>'\n";
    const site = join(import.meta.dirname, "..");
    const root = repository({
      "src/components/ReleaseCode.astro": readFileSync(join(site, "src/components/ReleaseCode.astro")),
      "src/copy.ts": readFileSync(join(site, "src/copy.ts")),
      "src/pages/index.astro": `---
import ReleaseCode from "../components/ReleaseCode.astro";
import compose from "../../compose.yaml?raw";
import commands from "../../start.txt?raw";
---
<ReleaseCode title="compose.yaml" content={compose} />
<ReleaseCode title="Terminal" content={commands} />`,
      "compose.yaml": compose,
    });
    symlinkSync(join(site, "node_modules"), join(root, "node_modules"));
    expect(build(root).exitCode).toBe(1);
    writeFileSync(join(root, "start.txt"), commands);
    const result = build(root);
    expect(result.exitCode, result.stderr.toString()).toBe(0);
    const template = document.createElement("template");
    template.innerHTML = readFileSync(join(root, "dist/index.html"), "utf8");
    const blocks = template.content.querySelectorAll("figure");
    expect(Array.from(blocks, (block) => block.querySelector("code")?.textContent)).toEqual([compose, commands]);
    expect(template.content.querySelectorAll("figcaption button").length).toBe(2);
  },
  BUILD_PAIR_TIMEOUT_MS,
);

test("Copy distinguishes unavailable, refused and successful clipboard writes and permits retry", async () => {
  const button = document.createElement("button");
  const content = "example:\n  value: '<fixture>'\n";
  await copyCode(button, content, undefined);
  expect(button.dataset["copy"]).toBe("unavailable");
  await copyCode(button, content, { writeText: () => Promise.reject(new Error("denied")) });
  expect(button.dataset["copy"]).toBe("failed");
  expect(button.disabled).toBe(false);
  let copied = "";
  await copyCode(button, content, {
    async writeText(value) {
      copied = value;
    },
  });
  expect(button.dataset["copy"]).toBe("copied");
  expect(copied).toBe(content);
});

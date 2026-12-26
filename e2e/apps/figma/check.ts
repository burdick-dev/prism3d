import { readFileSync } from "node:fs";
import { expect, type Locator, type Page, test } from "@playwright/test";
import spec from "../../../shared/web/figma-components.json" with { type: "json" };
import { compare, components } from "./compare";
import { measure } from "./measure";

const observed = new Set<string>();
const mapped = new Set<string>();
const elements = new Set<string>();
const missing = new Set<string>();
const owner = process.env["PRISM3D_BROWSER_APP"];
const budget = readFileSync(new URL("./ratchet.txt", import.meta.url), "utf8")
  .split("\n")
  .filter((line) => line.startsWith(`${owner}-`));

test.beforeEach(async ({ page, baseURL }) => {
  await page.route("**/*", (route) =>
    new URL(route.request().url()).origin === baseURL ? route.fallback() : route.abort(),
  );
  await page.emulateMedia({ reducedMotion: "reduce" });
});

function publications(app: string): string[] {
  const manifest: unknown = JSON.parse(
    readFileSync(new URL(`../../../apps/${app}/web/manifest.json`, import.meta.url), "utf8"),
  );
  if (!manifest || typeof manifest !== "object" || !("elements" in manifest) || !Array.isArray(manifest.elements))
    throw new Error(`Invalid ${app} manifest`);
  return manifest.elements.map((element: unknown) => {
    if (!element || typeof element !== "object" || !("tag" in element) || typeof element.tag !== "string")
      throw new Error(`Missing ${app} element tag`);
    return element.tag;
  });
}

test.afterAll(() => {
  if (!owner) throw new Error("Missing app selection");
  const unmapped = publications(owner).filter((tag) => !elements.has(tag));
  console.log(`Unmapped ${owner} publications: ${unmapped.join(", ")}`);
  if (owner === "printers") {
    console.log(`Other Figma masters: ${spec.other.join(", ")}`);
    console.log(`Unmapped production publications: ${publications("production").join(", ")}`);
  }
  const variants = new Set([...mapped].map((key) => key.slice(key.indexOf(" | ") + 3)));
  const notMapped = Object.entries(components).flatMap(([name, states]) => {
    const absent = Object.keys(states).filter((variant) => !variants.has(`${name} | ${variant}`));
    return absent.length === Object.keys(states).length ? [name] : absent.map((variant) => `${name} ${variant}`);
  });
  console.log(`Figma variants not mapped in ${owner}: ${notMapped.join(", ")}`);
  console.log(`Unmapped ${owner} parts: ${[...missing].join(", ")}`);
  console.log(`${owner}: ${mapped.size} mappings, ${observed.size} existing differences`);
  const added = [...observed].filter((line) => !budget.includes(line));
  const stale = budget.filter((line) => !observed.has(line));
  expect({ added, stale }, "Figma differences: fix new ones; delete stale lines from ratchet.txt").toEqual({
    added: [],
    stale: [],
  });
});

function measurement(name: string, id: string) {
  if (name !== "Field" && name !== "Checkbox") return id;
  if (id === "root") return "group";
  return id === "label" ? "controlLabel" : id;
}

export async function checkComponent(
  page: Page,
  usage: string,
  name: string,
  variant: string,
  targets: Readonly<Record<string, Locator>>,
) {
  const parts = components[name]?.[variant];
  const key = `${usage} | ${name} | ${variant}`;
  if (!parts || mapped.has(key)) throw new Error(`Missing or duplicate Figma mapping: ${key}`);
  for (const id of Object.keys(targets)) {
    if (!Object.hasOwn(parts, id)) throw new Error(`Missing Figma part: ${key} | ${id}`);
  }
  const tag = usage.split(":")[0];
  if (!tag) throw new Error(`Missing owning element: ${key}`);
  elements.add(tag);
  mapped.add(key);
  await page.evaluate(async () => {
    if (document.getElementById("figma-motion")) return;
    const style = document.createElement("style");
    style.id = "figma-motion";
    style.textContent = "*, *::before, *::after { transition: none !important; animation: none !important; }";
    document.head.append(style);
    await document.fonts.load('16px "Figtree Variable"');
    await document.fonts.ready;
    await new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done())));
  });
  for (const [id, part] of Object.entries(parts)) {
    const locator = targets[id];
    if (!locator) {
      missing.add(`${usage} ${name}.${id}`);
      continue;
    }
    await expect(locator).toBeVisible();
    const facts = await measure(locator, measurement(name, id), tag);
    if (!facts) {
      missing.add(`${usage} ${name}.${id}`);
      continue;
    }
    for (const { property, design, actual } of compare(part, facts)) {
      observed.add(`${key} | ${id}.${property} | ${design} -> ${actual}`);
    }
  }
}

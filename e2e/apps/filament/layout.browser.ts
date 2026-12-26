import { expect, type Locator, type Page, test } from "@playwright/test";
import { card, overview, page as results } from "../../../apps/filament/web/src/catalog/__tests__/fixtures";
import type { Group } from "../../../apps/filament/web/src/data/spools";
import { listed } from "../../../apps/filament/web/src/my-spools/__tests__/fixtures";
import { places } from "../../../apps/filament/web/src/places/__tests__/answers";
import { emptyStock, fixture, json } from "./api";

async function enlargeText(page: Page) {
  await page.evaluate(async () => {
    document.documentElement.style.fontSize = "24px";
    await document.fonts.ready;
  });
}

async function expectSeparate(...parts: Locator[]) {
  const boxes = [];
  for (const part of parts) {
    await expect(part).toBeVisible();
    const box = await part.boundingBox();
    if (!box) throw new Error(`Expected a visible ${part}`);
    for (const other of boxes) {
      const overlapX = Math.min(box.x + box.width, other.x + other.width) - Math.max(box.x, other.x);
      const overlapY = Math.min(box.y + box.height, other.y + other.height) - Math.max(box.y, other.y);
      expect(Math.min(overlapX, overlapY), `${part} overlaps ${other.part}`).toBeLessThanOrEqual(0);
    }
    boxes.push({ ...box, part });
  }
}

test.describe("large text on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 } });

  test("the reusable spool heading and add-type button do not overlap", async ({ context, page }) => {
    await fixture(context, { "GET /api/filament/places": json(places) });
    await page.goto("/filament/places");
    const reusable = page.getByRole("region", { name: "Reusable spools" });
    const heading = reusable.getByRole("heading");
    const button = reusable.getByRole("button", { name: "+ Type" });
    await expect(button).toBeVisible();
    await enlargeText(page);
    await expectSeparate(heading, button);
  });

  for (const name of ["Sunlu dryer", "Dry cabinet"]) {
    test(`${name} actions wrap clear of the name and description`, async ({ context, page }) => {
      await fixture(context, { "GET /api/filament/places": json(places) });
      await page.goto("/filament/places");
      const place = page.getByRole("region", { name });
      // The inline link includes overflowing text even when the heading's box shrinks to zero.
      const title = place.getByRole("link", { name, exact: true });
      const description = place.getByRole("paragraph").first();
      const code = place.getByRole("link", { name: `Code for ${name}` });
      const actions = [code, place.getByRole("button", { name: "Edit", exact: true })];
      if (name === "Sunlu dryer") actions.push(place.getByRole("button", { name: `Record drying in ${name}` }));
      await expect(code).toBeVisible();
      await enlargeText(page);
      await expectSeparate(title, ...actions, description);
      expect(await code.evaluate((node) => node.getBoundingClientRect().top)).toBeGreaterThanOrEqual(
        await description.evaluate((node) => node.getBoundingClientRect().bottom),
      );
    });
  }

  test("catalog temperature tiles fit without sideways scrolling", async ({ context, page }) => {
    await fixture(context, {
      "GET /api/filament/catalog": json(overview),
      "GET /api/filament/catalog/filaments": json(results([card("polymaker-polyterra-pla", "PolyTerra PLA")])),
    });
    await page.goto("/filament/catalog");
    await expect(page.getByRole("definition").nth(2)).toBeVisible();
    await enlargeText(page);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  });
});

const materials = [
  ["ABS", 6],
  ["ASA", 1],
  ["PC", 1],
  ["PETG", 1],
  ["PLA", 2],
] as const;

const groups: Group[] = materials.map(([material, count], i) => ({
  filament: {
    id: material,
    brand: "Fixture Filament",
    name: `${material} Basic`,
    material,
    diameters: [1.75],
    drying: null,
  },
  spools: Array.from({ length: count }, (_, n) => listed(`M2A${i + 2}${n + 2}`, `Layout ${material} ${n + 1}`)),
}));
const unrelated: Group = {
  filament: {
    id: "untagged",
    brand: "Fixture Filament",
    name: "Not in search",
    material: "PLA",
    diameters: [1.75],
    drying: null,
  },
  spools: [listed("N8T42", "Cotton White")],
};

test("inventory packs unequal cards into four, three, two and one non-overlapping columns", async ({
  context,
  page,
}) => {
  await fixture(context, {
    "GET /api/filament/spools": json({
      ...emptyStock,
      counts: { ...emptyStock.counts, spools: 12 },
      groups: [...groups, unrelated],
    }),
  });
  await page.goto("/filament/spools");
  await page.getByRole("searchbox", { name: "Find a spool" }).fill("layout");
  const cards = page.getByRole("region", { name: /^Fixture Filament / });
  await expect(cards).toHaveCount(5);
  await expect(cards.getByRole("listitem")).toHaveCount(11);
  // Without a release sidebar, the viewport gives the list the available inline size directly.
  for (const [width, columns] of [
    [1700, 4],
    [1300, 3],
    [900, 2],
    [600, 1],
  ] as const) {
    await page.setViewportSize({ width, height: 1000 });
    await expect
      .poll(() =>
        cards.evaluateAll((nodes) => {
          const boxes = nodes.map((node) => node.getBoundingClientRect());
          const top = Math.min(...boxes.map((box) => box.top));
          const left = (box: DOMRect) => Math.round(box.left);
          const overlaps = boxes.some((box, index) =>
            boxes
              .slice(index + 1)
              .some(
                (other) =>
                  box.left < other.right - 1 &&
                  other.left < box.right - 1 &&
                  box.top < other.bottom - 1 &&
                  other.top < box.bottom - 1,
              ),
          );
          const gaps = boxes.map(
            (box) =>
              box.top -
              Math.max(
                top,
                ...boxes
                  .filter((other) => left(other) === left(box) && other.bottom <= box.top)
                  .map((other) => other.bottom),
              ),
          );
          return {
            columns: new Set(boxes.map(left)).size,
            unequal: Math.max(...boxes.map((box) => box.height)) > Math.min(...boxes.map((box) => box.height)),
            overlaps,
            extraGaps: gaps.filter((gap) => gap > 21),
          };
        }),
      )
      .toEqual({ columns, unequal: true, overlaps: false, extraGaps: [] });
  }
});

import { expect, type Page, test } from "@playwright/test";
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
    const title = await heading.boundingBox();
    const action = await button.boundingBox();
    if (!title || !action) throw new Error("Expected a visible heading and add-type button");
    const overlapX = Math.min(title.x + title.width, action.x + action.width) - Math.max(title.x, action.x);
    const overlapY = Math.min(title.y + title.height, action.y + action.height) - Math.max(title.y, action.y);
    expect(Math.min(overlapX, overlapY)).toBeLessThanOrEqual(0);
  });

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

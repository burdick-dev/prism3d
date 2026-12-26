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

  for (const [path, choice] of [
    ["/filament/import", "Spoolman export"],
    ["/filament/spools/new?custom", "One of your spools"],
  ] as const) {
    test(`selecting ${choice} keeps the radio aligned with the other choices`, async ({ context, page }) => {
      await fixture(context, { "GET /api/filament/spools": json(emptyStock) });
      await page.goto(path);
      const group = page.getByRole("radiogroup");
      const option = group.getByRole("radio", { name: choice });
      await expect(option).toBeVisible();
      await enlargeText(page);
      await option.check();
      await expect(option).toBeChecked();
      const lefts = await group
        .getByRole("radio")
        .evaluateAll((nodes) => nodes.map((node) => node.getBoundingClientRect().x));
      expect(lefts.length).toBeGreaterThan(1);
      expect(new Set(lefts).size).toBe(1);
    });
  }

  test("the custom spool catalog picker fits a full line of enlarged text between its insets", async ({
    context,
    page,
  }) => {
    await fixture(context, {});
    await page.goto("/filament/spools/new?custom");
    const picker = page.getByRole("combobox", { name: "Catalog filament" });
    await expect(picker).toBeVisible();
    await enlargeText(page);
    const contentHeight = await picker.evaluate((node) => {
      const style = getComputedStyle(node);
      return node.clientHeight - Number.parseFloat(style.paddingTop) - Number.parseFloat(style.paddingBottom);
    });
    // The Body style has a 30px line at 150% text size.
    expect(contentHeight).toBeGreaterThanOrEqual(30);
  });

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

for (const [width, opener, fieldWidth] of [
  [390, "+ Place", 340],
  [1066, "Add a place", 582],
] as const) {
  test(`the place form keeps its fields inside the dialog at ${width}px with enlarged text`, async ({
    context,
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await fixture(context, { "GET /api/filament/places": json(places) });
    await page.goto("/filament/places");
    await page.getByRole("button", { name: opener }).click();
    const dialog = page.getByRole("dialog", { name: "Add a place" });
    await dialog.getByRole("checkbox", { name: "Divide into columns and rows" }).check();
    await enlargeText(page);
    const name = dialog.getByRole("textbox", { name: "Name" });
    const columns = dialog.getByRole("textbox", { name: "Columns" });
    const rows = dialog.getByRole("textbox", { name: "Rows" });
    await expectSeparate(name, columns, rows);
    // On a phone the sheet reserves two 24px insets and a 1px border at this text size.
    await expect(name).toHaveCSS("width", `${fieldWidth}px`);
    await expect(dialog).toHaveCSS("border-top-left-radius", "21px");
    expect(await dialog.evaluate((node) => node.scrollWidth - node.clientWidth)).toBe(0);
  });
}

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

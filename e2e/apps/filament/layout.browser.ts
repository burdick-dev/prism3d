import { expect, test } from "@playwright/test";
import { listed } from "../../../web/src/filament/__tests__/spool-fixtures";
import type { Group } from "../../../web/src/filament/data/spools";
import { emptyStock, fixture, json } from "./api";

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

test("inventory packs unequal cards into four, three, two and one non-overlapping columns", async ({
  context,
  page,
}) => {
  await fixture(context, {
    "GET /api/filament/spools": json({ ...emptyStock, counts: { ...emptyStock.counts, spools: 11 }, groups }),
  });
  await page.goto("/filament/spools");
  await page.getByRole("searchbox", { name: "Find a spool" }).fill("layout");
  const cards = page.getByRole("region", { name: /^Fixture Filament / });
  await expect(cards).toHaveCount(5);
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
          return { columns: new Set(boxes.map(left)).size, overlaps, extraGaps: gaps.filter((gap) => gap > 21) };
        }),
      )
      .toEqual({ columns, overlaps: false, extraGaps: [] });
  }
});

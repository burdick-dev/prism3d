import { expect, type Locator, test } from "@playwright/test";
import { card, printer, workshopApi } from "./workshop-fixture";

async function box(locator: Locator) {
  const measured = await locator.boundingBox();
  if (!measured) throw new Error("Fleet control is not laid out");
  return measured;
}

test("search and available controls share the desktop row without shifting results; controls wrap below on a phone", async ({
  page,
}) => {
  const fleet = [
    printer("atlas", "Atlas"),
    printer("beta", "Beta", { job_state: "printing", remaining_seconds: 120 }),
    printer("core", "Core", { job_state: "printing", remaining_seconds: 60 }),
  ];
  await page.setViewportSize({ width: 1280, height: 900 });
  await workshopApi(page, () => fleet);
  await page.goto("/");
  const search = page.getByRole("textbox", { name: "Find a printer" });
  const group = page.getByRole("combobox", { name: "Group by" });
  const sort = page.getByRole("combobox", { name: "Sort printing jobs" });
  async function gaps(status: string, count: string, controls: readonly Locator[] = []) {
    await page.getByRole("button", { name: status, exact: true }).click();
    const field = await box(search);
    const heading = await box(page.getByRole("heading", { name: count, exact: true }));
    const first = await box(page.getByRole("article").first());
    for (const control of controls) {
      const position = await box(control);
      expect(position.x).toBeGreaterThan(field.x + field.width);
      expect(position.y).toBeCloseTo(field.y);
    }
    return { searchToCount: heading.y - (field.y + field.height), countToCard: first.y - (heading.y + heading.height) };
  }
  const idle = await gaps("Idle: 1", "1 printer");
  const all = await gaps("All printers: 3", "3 printers", [group]);
  const active = await gaps("Printing: 2", "2 printers", [group, sort]);
  for (const measured of [all, active]) {
    expect(measured.searchToCount).toBeCloseTo(idle.searchToCount);
    expect(measured.countToCard).toBeCloseTo(idle.countToCard);
  }
  await group.selectOption({ label: "Printer model" });
  const grouped = await gaps("Printing: 2", "2 printers", [
    group,
    page.getByRole("combobox", { name: "Only show" }),
    sort,
  ]);
  expect(grouped.searchToCount).toBeCloseTo(idle.searchToCount);

  const count = page.getByRole("heading", { name: "2 printers", exact: true });
  for (const width of [840, 390]) {
    await page.setViewportSize({ width, height: 844 });
    await expect
      .poll(async () => {
        const heading = await box(count);
        return (await box(group)).y - (heading.y + heading.height);
      })
      .toBeGreaterThan(0);
  }
});

test("a phone card gives long printer and file names one line and retains their full titles", async ({ page }) => {
  const name = "Garage enclosure printer by the back door";
  const file = "enclosure-lid-with-hinges-and-cable-pass-through-v12-final.gcode";
  await page.setViewportSize({ width: 390, height: 844 });
  await workshopApi(page, () => [printer("atlas", name, { job_state: "printing", job_name: file })]);
  await page.goto("/");
  const atlas = card(page, name);
  for (const [title, element] of [
    [name, atlas.getByRole("heading", { name, exact: true })],
    [file, atlas.getByText(file, { exact: true })],
  ] as const) {
    await expect(element).toHaveAttribute("title", title);
    const layout = await element.evaluate((node) => {
      const range = document.createRange();
      range.selectNodeContents(node);
      const tops = new Set([...range.getClientRects()].map((rect) => Math.round(rect.top)));
      return { lines: tops.size, clipped: node.scrollWidth > node.clientWidth };
    });
    expect(layout).toEqual({ lines: 1, clipped: true });
  }
});

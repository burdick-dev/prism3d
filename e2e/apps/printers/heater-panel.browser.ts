import { expect, type Locator, test } from "@playwright/test";
import type { History } from "../../../apps/printers/web/src/elements/history/history-data";
import { card, printer, workshopApi } from "./workshop-fixture";

async function box(element: Locator) {
  const measured = await element.boundingBox();
  if (!measured) throw new Error("Heater or panel is not laid out");
  return measured;
}

test("a heater opens below or above its tile as room allows, and becomes a phone sheet", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 2000 });
  await workshopApi(page, () => [
    printer("atlas", "Atlas", {
      toolheads: [
        { label: "T1", temperature: 38, target: 45, active: true },
        { label: "T2", temperature: null, target: null, active: false },
      ],
      settable: ["T1"],
    }),
  ]);
  const history: History = {
    from: 1_800_000_000,
    to: 1_800_086_400,
    job_started: null,
    points: [
      { at: 1_800_086_300, value: 32, target: 45 },
      { at: 1_800_086_400, value: 38, target: 45 },
    ],
    stats: { now: 38, avg: 35, min: 32, max: 38 },
  };
  await page.route("**/api/printers/atlas/history?*", (route) => {
    const params = new URL(route.request().url()).searchParams;
    // The first "print" read falls back to the past day when there is no job.
    const range = params.get("range");
    if (params.get("series") !== "T1" || (range !== "print" && range !== "24h")) return route.fallback();
    return route.fulfill({ json: history });
  });
  await page.route("**/api/printers/atlas/controls", (route) => {
    if (route.request().method() !== "POST") return route.fallback();
    expect(route.request().postDataJSON()).toEqual({ control: "set_temperature", heater: "T1", target: 999 });
    return route.fulfill({ status: 422, json: { error: "out_of_range" } });
  });
  await page.goto("/");
  const tile = card(page, "Atlas").getByRole("button", { name: /^T1 / });
  const panel = page.getByRole("dialog", { name: "T1", exact: true });
  await expect(tile).toBeVisible();
  const under = await box(tile);
  await tile.click();
  expect((await box(panel)).y).toBeGreaterThanOrEqual(under.y + under.height);
  const graph = panel.getByRole("region", { name: "History" });
  await expect(graph.getByRole("button", { name: "24 h" })).toHaveAttribute("aria-pressed", "true");
  const sample = graph.getByRole("table", { name: "Nozzle history" }).getByRole("cell", { name: "38°", exact: true });
  await expect(sample).toHaveCount(1);
  await panel.getByText("Details and Set temperature", { exact: true }).click();
  await expect(panel.getByRole("button", { name: "Set temperature", exact: true })).toHaveCount(0);
  await panel.getByLabel("Temperature in degrees").fill("999");
  await panel.getByRole("button", { name: "Heat to 999°" }).click();
  await expect(panel.getByRole("alert")).toHaveAttribute("data-error", "outOfRange");
  await expect(panel.getByRole("alert")).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);

  await page.setViewportSize({ width: 1280, height: Math.ceil(under.y + under.height + 24) });
  const lower = await box(tile);
  await tile.click();
  await expect
    .poll(async () => {
      const above = await box(panel);
      return above.y >= 0 && above.y + above.height <= lower.y;
    })
    .toBe(true);
  await page.setViewportSize({ width: 1280, height: 2000 });
  await expect.poll(async () => (await box(panel)).y).toBeGreaterThanOrEqual(under.y + under.height);

  await page.setViewportSize({ width: 390, height: 844 });
  for (const reopen of [false, true]) {
    if (reopen) await tile.click();
    await expect
      .poll(async () => {
        const { x, y, width, height } = await box(panel);
        return [Math.round(x), Math.round(width), Math.round(y + height)];
      })
      .toEqual([0, 390, 844]);
    await page.mouse.click(195, 40);
    await expect(panel).toHaveCount(0);
  }
});

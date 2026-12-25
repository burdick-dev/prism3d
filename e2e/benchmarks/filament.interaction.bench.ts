import { expect } from "@playwright/test";
import { test } from "../owner-session";
import { benchmark, liveUpdate } from "./interaction";

test("Filament: stock import to live My Spools link", async ({ page, context }, info) => {
  const stream = page.waitForResponse("**/api/filament/events");
  await page.goto("/filament/spools");
  await expect(page.getByRole("region", { name: "Start your filament inventory" })).toBeVisible();
  expect((await stream).headers()["content-type"]).toBe("text/event-stream");
  const writer = await context.newPage();
  await writer.goto("/filament/spools");
  await page.bringToFront();
  await benchmark(info, info.title, async (round) => {
    const color = `Stream sample ${round}`;
    const file = [
      "short_code,brand,material,material_type,color,location,remaining_grams,empty_spool_weight,spool_spool_type",
      `STREAM-${round},Bambu Lab,PLA,Matte,${color},,800,200,Plastic`,
      "",
    ].join("\n");
    const data = { source: "filament_profiles", file, currency: "USD", refills: [] };
    const sample = await liveUpdate(
      page,
      writer,
      { path: "/api/filament/import", status: 201, data },
      { selector: 'main a[href^="/filament/spools/"]', text: color },
    );
    await expect(page.getByRole("link", { name: color, exact: true })).toBeVisible();
    return sample;
  });
});

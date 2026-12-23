import { expect, test } from "@playwright/test";
import { printerFixture, snapmakerU1 } from "./printer-fixture";
import { signIn } from "./sign-in";

for (const width of [390, 1356]) {
  test(`U1 reports local firmware, nozzles and configured mode without a cloud connection at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    const printer = printerFixture({
      id: "u1",
      name: "Workshop U1",
      status: "connected",
      model: snapmakerU1,
      job_state: "printing",
      job_name: "Fixture.gcode",
      job_progress: 0.42,
      remaining_seconds: 2100,
      bed_temp: 58,
      chamber_temp: 34,
      details: {
        firmware_version: "2.0.0",
        configured_mode: "cloud",
        bed_target: 60,
      },
      toolheads: [
        { diameter: 0.4, temperature: 32 },
        { diameter: 0.4, temperature: 210 },
        { diameter: 0.6, temperature: null },
        { diameter: null, temperature: 27 },
      ].map(({ diameter, temperature }, i) => ({
        label: `T${i + 1}`,
        temperature,
        target: i === 1 ? 215 : 0,
        active: i === 1,
        nozzle: {
          diameter,
          material: null,
          flow: null,
          wear: null,
          max_temp: null,
          serial: null,
          filament: null,
          filament_id: null,
          filament_color: null,
        },
      })),
    });
    await page.route("**/api/printers/events", (route) => route.abort());
    await page.route("**/api/printers", (route) => route.fulfill({ json: [printer] }));
    const commands: string[] = [];
    page.on("request", (request) => {
      if (request.method() !== "GET" && request.url().includes("/api/printers/u1/")) commands.push(request.url());
    });
    await signIn(page);
    const card = page.getByRole("article", { name: printer.name });
    const pill = card.getByRole("button", { name: "Moonraker · on your network" });
    await expect(card.getByText("Firmware 2.0.0")).toBeVisible();
    const tiles = card.getByRole("list", { name: "Nozzle diameters" }).getByRole("listitem");
    await expect(tiles).toHaveCount(4);
    const sizes = tiles.getByRole("strong");
    await expect.poll(async () => (await sizes.allTextContents()).map(Number.parseFloat)).toEqual([0.4, 0.4, 0.6]);
    // A toolhead that reports no nozzle has no size to show.
    await expect(tiles.nth(3).getByRole("strong")).toHaveCount(0);
    await pill.click();
    const panel = page.getByRole("dialog", { name: "Connection" });
    const mode = panel.getByRole("term").and(panel.getByText("Mode set on the printer", { exact: true }));
    expect(await mode.evaluate((term) => term.nextElementSibling?.textContent)).toBe("Cloud mode");
    await panel.getByRole("button", { name: "Close" }).click();
    await expect(pill).toBeFocused();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    expect(commands).toEqual([]);
  });
}

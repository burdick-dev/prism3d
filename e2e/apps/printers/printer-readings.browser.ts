import { expect, type Locator, test } from "@playwright/test";
import type { NozzleInfo } from "../../../apps/printers/web/src/fleet-data/details";
import type { PrinterModel } from "../../../apps/printers/web/src/fleet-data/printers";
import { card, printer, workshopApi } from "./workshop-fixture";

const bambu: PrinterModel = {
  id: "bambu-x1c",
  name: "Bambu Lab X1 Carbon",
  description: "Enclosed printer",
  protocol: "bambu",
  drawing: "enclosed",
};

function nozzle(diameter: number | null): NozzleInfo {
  return {
    diameter,
    material: null,
    flow: null,
    wear: null,
    max_temp: null,
    serial: null,
    filament: null,
    filament_id: null,
    filament_color: null,
  };
}

async function ductPositions(duct: Locator) {
  await duct.evaluate(() => document.fonts.ready);
  return duct.getByRole("button").evaluateAll((buttons) =>
    buttons.map((button) => {
      const { x, y, width, height } = button.getBoundingClientRect();
      return { x, y, width, height };
    }),
  );
}

for (const width of [390, 1356]) {
  test.describe(`${width}px`, () => {
    test.use({ viewport: { width, height: 900 } });

    test("the air duct selection keeps both controls in place when the reported mode changes", async ({ page }) => {
      let mode = 0;
      await workshopApi(page, () => [printer("atlas", "Atlas", { details: { air_duct: { mode, modes: [0, 1] } } })]);
      await page.goto("/");
      const duct = card(page, "Atlas").getByRole("group", { name: "Air duct" });
      await expect(duct.getByRole("button", { name: "Air duct: Cooling", pressed: true })).toBeVisible();
      const before = await ductPositions(duct);
      expect(before).toHaveLength(2);
      mode = 1;
      await page.reload();
      await expect(duct.getByRole("button", { name: "Air duct: Heating", pressed: true })).toBeVisible();
      expect(await ductPositions(duct)).toEqual(before);
    });

    test("a preparation warning is advisory and disappears at layer one", async ({ page }) => {
      let layer = 0;
      await workshopApi(page, () => [
        printer("atlas", "Atlas", {
          model: bambu,
          job_state: "printing",
          job_name: "Bracket.3mf",
          details: { layer, total_layers: 26, preparing: "Heating the bed" },
          preparation_result: "change",
        }),
      ]);
      await page.goto("/");
      const atlas = card(page, "Atlas");
      const warning = atlas.getByRole("status", { name: "Automatic plate check" });
      await expect(warning.getByRole("paragraph")).toHaveAttribute("data-result", "change");
      await expect(warning.getByRole("paragraph")).toHaveAttribute("data-warning", "true");
      await expect(warning.getByRole("button")).toHaveCount(0);
      await expect(atlas.getByRole("progressbar", { name: "Preparing" })).toBeVisible();
      await expect(atlas.getByText("Heating the bed", { exact: true })).toBeVisible();
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
      layer = 1;
      await page.reload();
      await expect(atlas).toBeVisible();
      await expect(warning).toHaveCount(0);
    });

    test("the U1 presents local firmware, reported nozzle sizes and configured mode without operating it", async ({
      page,
    }) => {
      const toolheads = [0.4, 0.4, 0.6, null].map((diameter, i) => ({
        label: `T${i + 1}`,
        temperature: i === 1 ? 210 : 30,
        target: i === 1 ? 215 : 0,
        active: i === 1,
        nozzle: nozzle(diameter),
      }));
      await workshopApi(page, () => [
        printer("u1", "Workshop U1", {
          job_state: "printing",
          job_name: "Fixture.gcode",
          job_progress: 0.42,
          bed_temp: 58,
          toolheads,
          details: { firmware_version: "2.0.0", configured_mode: "cloud", bed_target: 60 },
        }),
      ]);
      const writes: string[] = [];
      page.on("request", (request) => {
        const { pathname } = new URL(request.url());
        if (request.method() !== "GET" && (pathname === "/api/printers/u1" || pathname.startsWith("/api/printers/u1/")))
          writes.push(pathname);
      });
      await page.goto("/");
      const u1 = card(page, "Workshop U1");
      await expect(u1.getByText("Firmware 2.0.0", { exact: true })).toBeVisible();
      const sizes = u1.getByRole("list", { name: "Nozzle diameters" }).getByRole("listitem");
      await expect(sizes).toHaveCount(4);
      await expect
        .poll(async () => (await sizes.getByRole("strong").allTextContents()).map(Number.parseFloat))
        .toEqual([0.4, 0.4, 0.6]);
      await expect(sizes.nth(3).getByRole("strong")).toHaveCount(0);
      const panel = page.getByRole("dialog", { name: "Connection" });
      await expect(panel).toBeHidden();
      const local = u1.getByRole("button", { name: "Moonraker · on your network" });
      await local.click();
      const configured = panel.getByRole("term").and(panel.getByText("Mode set on the printer", { exact: true }));
      expect(await configured.evaluate((term) => term.nextElementSibling?.textContent)).toBe("Cloud mode");
      await panel.getByRole("button", { name: "Close" }).click();
      await expect(local).toBeFocused();
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
      expect(writes).toEqual([]);
    });
  });
}

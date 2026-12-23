import { expect, test } from "@playwright/test";
import { openWorkshop, workshopApi } from "./workshop-fixture";

const api = "/api/printers/timelapses";

for (const width of [390, 1356]) {
  test(`timelapse capture is opt-in and a Bambu file must be explicitly selected at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await workshopApi(page, () => []);
    const printer = { id: "one", name: "Atlas", bambu: true, mode: "off" };
    const clip = {
      id: "clip",
      revision: "first",
      incomplete: false,
      printer_id: printer.id,
      printer_name: printer.name,
      name: "Case.3mf",
      kind: "bambu",
      created_at: 1800000000,
      layers: null,
      duration: null,
      state: "review",
      error: null,
      render: null,
      choices: [
        { id: "a", name: "one.mp4" },
        { id: "b", name: "two.avi" },
      ],
    };
    await page.route(`**${api}`, (route) => route.fulfill({ json: { printers: [printer], clips: [clip] } }));
    await page.route(`**${api}/settings`, (route) => {
      expect(route.request().postDataJSON()).toEqual({ printers: [{ id: "one", mode: "bambu", expected: "off" }] });
      printer.mode = "bambu";
      return route.fulfill({ status: 204 });
    });
    await page.route(`**${api}/clip/attach`, (route) => {
      expect(route.request().postDataJSON()).toEqual({ choice_id: "b" });
      clip.state = "processing";
      return route.fulfill({ status: 202 });
    });

    await openWorkshop(page);
    await page.getByRole("link", { name: "Timelapses", exact: true }).click();
    await page.getByRole("link", { name: "Capture settings" }).click();
    const mode = page.getByRole("combobox", { name: /Atlas/ });
    await expect(mode).toHaveValue("off");
    await mode.selectOption("bambu");
    await page.getByRole("button", { name: "Apply to new prints" }).click();
    await expect(page.getByRole("status")).toBeVisible();
    await expect(page.getByRole("button", { name: "Apply to new prints" })).toBeDisabled();
    await page.getByRole("link", { name: "Timelapses", exact: true }).click();
    await page.getByRole("button", { name: /Review files/ }).click();
    const attach = page.getByRole("button", { name: "Attach to print" });
    await expect(attach).toBeDisabled();
    await page.getByRole("radio", { name: /two.avi/ }).check();
    await attach.click();
    await expect(attach).toHaveCount(0);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  });
}

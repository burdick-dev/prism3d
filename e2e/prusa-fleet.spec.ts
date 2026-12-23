import { expect, type Page, test } from "@playwright/test";
import { signIn } from "./sign-in";

const base = "/api/printers/prusa-connect";
const target = {
  id: "5d21484d-2daf-45fb-a88b-b72f343bcd00",
  account_id: "08f850bd-74c3-468e-a955-d3b142100099",
  revision: "939e6577-9692-4189-a2bf-faad004badb8",
};
const edits = { name: "Comet", location: "Loft" };
const telemetry = {
  firmware: "6.2.0",
  nozzle_diameter_mm: 0.4,
  progress_percent: 46.5,
  time_remaining_seconds: 3900,
  estimated_end: "2026-12-20T13:05:00Z",
  nozzle_temperature_c: 214.6,
  nozzle_target_temperature_c: 215,
  bed_temperature_c: 54.2,
  bed_target_temperature_c: 60,
};

async function mixedFleet(page: Page) {
  const shared = {
    id: "atlas",
    name: "Atlas",
    model: { id: "snapmaker-u1", name: "Snapmaker U1", protocol: "moonraker", drawing: "toolchanger" },
    status: "connected",
    job_state: "standby",
    toolheads: [],
    light_on: null,
    bed_temp: 25,
  };
  let removed = false;
  const printer = {
    ...target,
    connection: "Studio account",
    name: "Personal XL",
    location: "Office",
    model: "XL",
    online: true,
    state: "IDLE",
    checked_at: "2026-12-20T12:00:00Z",
  };
  await page.route("**/api/printers", (route) => route.fulfill({ json: [shared] }));
  await page.route("**/api/printers/events", (route) => route.abort());
  await page.route("**/api/printers/{display-preference,camera-preferences}", (route) =>
    route.fulfill({ status: 404 }),
  );
  await page.route(`**${base}`, (route) => route.fulfill({ json: { printers: removed ? [] : [printer] } }));
  await page.route(`**${base}/*`, (route) => {
    const request = route.request();
    expect(request.method()).toBe("POST");
    if (request.url().endsWith("/poll")) {
      expect(request.postDataJSON()).toEqual({ account_id: target.account_id, revision: target.revision });
    } else if (request.url().endsWith("/edit")) {
      expect(request.postDataJSON()).toEqual({ ...target, ...edits });
      Object.assign(printer, edits);
    } else {
      expect(request.postDataJSON()).toEqual(target);
      if (request.url().endsWith("/refresh")) Object.assign(printer, { state: "PRINTING", telemetry });
      else {
        expect(new URL(request.url()).pathname.split("/").at(-1)).toBe("remove");
        removed = true;
      }
    }
    return route.fulfill({ status: 204 });
  });
  await signIn(page);
  return { removed: () => removed };
}

for (const width of [390, 1356]) {
  test(`private Prusa printer in Cards, Compact and Cameras at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    const fleet = await mixedFleet(page);
    const card = page.getByRole("article", { name: "Personal XL" });
    const layout = page.getByRole("group", { name: "Fleet view" });
    await expect(page.getByRole("button", { name: "All printers: 2" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Idle: 2" })).toBeVisible();
    await expect(page.getByRole("heading", { name: "No printers yet" })).toHaveCount(0);
    await expect(card.getByRole("heading", { name: "Personal XL" })).toBeVisible();
    await expect(card.getByText("Prusa Connect", { exact: true })).toBeVisible();
    await expect(card.getByText("Idle", { exact: true })).toBeVisible();
    await expect(card.getByText(/Last checked/)).toBeVisible();
    await expect(card.getByText("Studio account")).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);

    await layout.getByRole("button", { name: "Compact" }).click();
    await expect(card.getByText("Studio account")).toBeHidden();
    await card.getByRole("button", { name: "Show details, Personal XL" }).press("Enter");
    await expect(card.getByText("Office")).toBeVisible();
    await card.getByRole("button", { name: "Refresh" }).click();
    await expect(card.getByText("Printing", { exact: true })).toBeVisible();
    await expect(card.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "46.5");
    await expect(card.getByText("1 h 5 m left")).toBeVisible();
    await expect(card.getByText("215°", { exact: true })).toBeVisible();
    await expect(card.getByText("at 215°", { exact: true })).toBeVisible();
    await expect(card.getByText("→ 60°")).toBeVisible();
    await expect(card.getByText("0.4 mm")).toBeVisible();
    await expect(card.getByRole("button", { name: /pause|stop|heater|nozzle|bed/i })).toHaveCount(0);
    await page.getByRole("button", { name: "Printing: 1" }).click();
    await expect(page.getByRole("heading", { name: "Atlas" })).toHaveCount(0);
    await layout.getByRole("button", { name: "Cameras" }).click();
    await expect(card.getByText("No camera")).toBeVisible();
    await expect(card.getByText(/Printing · 46.5% · 1 h 5 m left/)).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await card.getByRole("button", { name: "Show full card, Personal XL" }).click();
    await expect(card.getByText("Studio account")).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await card.getByRole("button", { name: "Return to camera, Personal XL" }).click();
    await expect(card.getByText("No camera")).toBeVisible();

    await page.getByRole("button", { name: "All printers: 2" }).click();
    await layout.getByRole("button", { name: "Cards" }).click();
    await card.getByRole("button", { name: "Actions for Personal XL" }).click();
    await page.getByRole("button", { name: "Edit printer" }).click();
    const edit = page.getByRole("dialog", { name: "Edit printer" });
    await edit.getByRole("textbox", { name: "Name" }).fill(edits.name);
    await edit.getByRole("textbox", { name: "Location" }).fill(edits.location);
    await edit.getByRole("button", { name: "Save changes" }).click();
    const updated = page.getByRole("article", { name: edits.name });
    await expect(updated.getByText(edits.location)).toBeVisible();
    await updated.getByRole("button", { name: `Actions for ${edits.name}` }).click();
    await page.getByRole("button", { name: "Remove printer" }).click();
    const dialog = page.getByRole("alertdialog", { name: `Remove ${edits.name}?` });
    await expect(dialog).toBeVisible();
    expect(fleet.removed()).toBe(false);
    await dialog.getByRole("button", { name: "Remove printer" }).click();
    await expect(updated).toHaveCount(0);
    await expect(page.getByRole("button", { name: "All printers: 1" })).toBeVisible();
    await expect(page.getByRole("heading", { name: "Atlas" })).toBeVisible();
    expect(fleet.removed()).toBe(true);
  });
}

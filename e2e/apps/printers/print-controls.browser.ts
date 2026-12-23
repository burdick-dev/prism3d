import { expect, type Page, test } from "@playwright/test";
import { card, printer, workshopApi } from "./workshop-fixture";

const endedAt = 1_800_000_000;

async function showPrint(page: Page) {
  let current = printer("atlas", "Atlas", {
    job_state: "printing",
    job_name: "bracket.gcode",
    job_progress: 0.62,
    light_on: false,
  });
  await workshopApi(page, () => [current]);
  await page.route("**/api/printers/atlas/controls", (route) => {
    const body: unknown = route.request().postDataJSON();
    const control = body && typeof body === "object" && "control" in body ? body.control : null;
    if (control === "pause" && current.job_state === "printing") current = { ...current, job_state: "paused" };
    else if (control === "resume" && current.job_state === "paused") current = { ...current, job_state: "printing" };
    else if (control === "light_on") current = { ...current, light_on: true };
    else if (control === "stop") current = { ...current, job_state: "cancelled", job_ended_at: endedAt };
    else return route.fulfill({ status: 409 });
    return route.fulfill({ status: 204 });
  });
  await page.route("**/api/printers/atlas/plate-cleared", (route) => {
    const body: unknown = route.request().postDataJSON();
    if (!body || typeof body !== "object" || !("ended_at" in body) || body.ended_at !== endedAt) {
      return route.fulfill({ status: 409 });
    }
    current = { ...current, plate_cleared: true };
    return route.fulfill({ status: 204 });
  });
  await page.goto("/");
  return card(page, "Atlas");
}

test("Pause describes its keyboard action, then paused and resumed reports change the offered control", async ({
  page,
}) => {
  const atlas = await showPrint(page);
  const pause = atlas.getByRole("button", { name: "Pause", exact: true });
  await pause.focus();
  await page.keyboard.press("Tab");
  await expect(atlas.getByRole("button", { name: "Stop", exact: true })).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await expect(pause).toBeFocused();
  const tooltip = atlas.getByRole("tooltip", { name: "Pause print" });
  await expect(tooltip).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(tooltip).toBeHidden();
  await expect(pause).toBeFocused();
  await page.keyboard.press("Enter");
  await atlas.getByRole("button", { name: "Resume", exact: true }).click();
  await expect(pause).toBeVisible();
});

test("phone print controls have safe target sizes and show the light switch state", async ({ page }) => {
  const width = 390;
  await page.setViewportSize({ width, height: 844 });
  const atlas = await showPrint(page);
  const stop = atlas.getByRole("button", { name: "Stop", exact: true });
  const light = atlas.getByRole("switch", { name: "Light on Atlas" });
  for (const control of [atlas.getByRole("button", { name: "Pause", exact: true }), stop, light]) {
    await expect(control).toBeVisible();
    const box = await control.boundingBox();
    if (!box) throw new Error("Print control is not laid out");
    expect(box.width).toBeGreaterThanOrEqual(44);
    expect(box.height).toBeGreaterThanOrEqual(44);
    expect(box.x).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width).toBeLessThanOrEqual(width);
  }
  await expect(stop.getByText("Stop", { exact: true })).toBeVisible();
  await expect(light).not.toBeChecked();
  await light.click();
  await expect(light).toBeChecked();
});

test("Stop requires confirmation and the stopped job remains until the plate is cleared", async ({ page }) => {
  const atlas = await showPrint(page);
  const stop = atlas.getByRole("button", { name: "Stop", exact: true });
  const dialog = page.getByRole("alertdialog", { name: "Stop the print on Atlas?" });
  await stop.click();
  await expect(dialog).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(stop).toBeFocused();
  await stop.click();
  await dialog.getByRole("button", { name: "Stop print" }).click();
  await expect(stop).toHaveCount(0);
  const clear = atlas.getByRole("button", { name: "Plate cleared" });
  await expect(clear).toBeVisible();
  await clear.click();
  await expect(clear).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Idle: 1" })).toBeVisible();
});

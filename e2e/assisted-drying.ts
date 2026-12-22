import { expect, type Locator, type Page } from "@playwright/test";
import { automatic, noOverflow } from "./place-sensors";

const assisted = "/api/filament/assisted-drying";
const temperature = 55;
const hours = 1.5;
const shortTarget = 9;
export const targets = { target_temperature_celsius: temperature, target_seconds: hours * 3600 };

function button(scope: Page | Locator, name: string) {
  return scope.getByRole("button", { name, exact: true });
}

export async function viewSession(page: Page) {
  await button(page, "View session").press("Enter");
  const dialog = page.getByRole("dialog", { name: "Drying session", exact: true });
  await expect(dialog).toBeVisible();
  await noOverflow(page, dialog);
  return dialog;
}

// Start a short plan while the installation is still open. The same dryer
// will be waiting for the Member after enrollment, not automatically stopped.
export async function guestDrying(admin: Page, guest: Page, code: string) {
  const dryer = await admin.request.post("/api/filament/places", { data: { kind: "dryer", name: "Basic dryer" } });
  expect(dryer.status()).toBe(201);
  const { code: place } = await dryer.json();
  await guest.goto(`/filament/places/${place}`);
  await expect(guest.getByRole("heading", { name: "Basic dryer", level: 1 })).toBeVisible();
  await expect(button(guest, "Plan a session")).toHaveCount(0);
  const path = `${assisted}/${place}`;
  const data = { spools: [code], target_temperature_celsius: temperature, target_hours: shortTarget / 3600 };
  expect((await guest.request.post(path, { data })).status()).toBe(403);
  const started = await admin.request.post(path, { data });
  expect(started.status()).toBe(201);
  const { id } = await started.json();
  const state = async () => (await guest.request.get(`${automatic}/${place}`)).json();
  const running = await state();
  expect(running).toMatchObject({
    power_linked: false,
    config: null,
    sessions: [{ id, status: "active", revision: expect.any(String), target_seconds: shortTarget }],
  });
  await guest.reload();
  const dialog = await viewSession(guest);
  await expect(dialog).toContainText(/view only/i);
  await expect(button(dialog, "Finish session")).toHaveCount(0);
  const { revision } = running.sessions[0];
  const finish = await guest.request.post(`${path}/${id}/finish`, { data: { revision } });
  expect(finish.status()).toBe(403);
  expect((await state()).sessions).toMatchObject([{ id, revision, status: "active", ended_at: null }]);
  return { place, id };
}

export async function pickSpool(page: Page, code: string) {
  const picker = page.getByRole("dialog", { name: "Add a spool to this session" });
  const search = picker.getByRole("searchbox", { name: "Find a spool" });
  await search.fill(code);
  const result = picker.getByRole("button", { name: code });
  await expect(result).toBeVisible();
  await noOverflow(page, picker);
  await search.press("Tab");
  await expect(result).toBeFocused();
  await page.keyboard.press("Enter");
}

export async function planSession(page: Page, place: string, code: string, detectedId?: string): Promise<string> {
  const opener = button(page, detectedId ? "Add a plan" : "Plan a session");
  await opener.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Plan a drying session" });
  await expect(dialog).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(opener).toBeFocused();
  await page.keyboard.press("Enter");
  const add = button(dialog, "Add a spool");
  await expect(add).toBeEnabled();
  await add.press("Enter");
  await pickSpool(page, code);
  await expect(dialog).toContainText(code);
  await noOverflow(page, dialog);
  await button(dialog, "Continue").press("Enter");

  const degrees = dialog.getByLabel("Target temperature (°C)");
  const duration = dialog.getByLabel("Target duration (hours)");
  const start = button(dialog, detectedId ? "Add plan to this run" : "Start session");
  // A custom spool without material guidance must not get invented targets.
  await expect(dialog).toContainText("No complete drying guidance");
  await expect(degrees).toHaveValue("");
  await expect(duration).toHaveValue("");
  await degrees.fill(String(temperature));
  await degrees.press("Tab");
  await expect(duration).toBeFocused();
  await duration.fill(String(hours));
  await noOverflow(page, dialog);
  const path = `${assisted}/${place}`;
  const response = page.waitForResponse((r) => r.url().endsWith(path) && r.request().method() === "POST");
  await start.press("Enter");
  const started = await response;
  expect(started.status()).toBe(201);
  await expect(dialog).toBeHidden();
  const url = started.url().replace(assisted, automatic);
  const { sessions } = await (await page.request.get(url)).json();
  const [active] = sessions;
  expect(active).toMatchObject({ ...targets, status: "active", id: detectedId ?? expect.any(String) });
  const { id } = active;
  return id;
}

export async function finishSession(page: Page, place: string, id: string) {
  await button(page, "Finish session").press("Enter");
  const dialog = page.getByRole("dialog", { name: "Finish this session?" });
  await expect(dialog.getByLabel("Finished")).not.toHaveValue("");
  await expect(dialog).toContainText("Actual duration");
  await noOverflow(page, dialog);
  const path = `${assisted}/${place}/${id}/finish`;
  const response = page.waitForResponse((r) => r.url().endsWith(path) && r.request().method() === "POST");
  await button(dialog, "Finish session").press("Enter");
  expect((await response).status()).toBe(204);
  await expect(dialog).toBeHidden();
}

export async function manualDrying(page: Page, basic: { place: string; id: string }, code: string) {
  await page.goto(`/filament/places/${basic.place}`);
  const current = await viewSession(page);
  await expect(current).toContainText("Target duration reached", { timeout: 12000 });
  await finishSession(page, basic.place, basic.id);
  const id = await planSession(page, basic.place, code);
  await viewSession(page);
  await finishSession(page, basic.place, id);
  const history = (await (await page.request.get(`/api/filament/spools/${code}`)).json()).drying;
  expect(history).toHaveLength(2);
  expect(history[0].hours * 3600).toBeLessThan(history[0].target_seconds);
  expect(history[1].hours * 3600).toBeGreaterThanOrEqual(history[1].target_seconds);
}

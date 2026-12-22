import { expect, type Locator, type Page, test } from "@playwright/test";

export const connection = "/api/settings/home-assistant";
const manualUrl = "http://home-assistant:8123";
const places = "/api/filament/places";
const climate = "/api/filament/place-climate";
const readings = "/api/home-assistant/climate/readings";
export const automatic = "/api/filament/automatic-drying";
const thresholds = { start_watts: 200, standby_watts: 5, start_seconds: 1, stop_seconds: 1 };
const dryer = "Probe and meter dryer";
const entities = {
  humidity: "sensor.dryer_humidity",
  temperature: "sensor.dryer_temperature",
  power: "sensor.dryer_power",
  energy: "sensor.dryer_energy",
};

type Host = "bundled" | "standalone" | { prefix: string };
type Binding = {
  place: string;
  revision: string;
  device_id: string;
  device_name: string;
  source: string;
  source_id: string;
  entities: Partial<typeof entities>;
};

// Don't allow all Home Assistant paths: printer power and the App's manual
// connection controls are still absent, even when place readings are available.
export function absentSensorRoute(path: string, app: boolean) {
  if (path.startsWith("/api/home-assistant")) return path !== readings;
  if (!path.startsWith(connection)) return false;
  if (path === `${connection}/devices`) return false;
  return app ? path !== `${connection}/status` : path !== connection && path !== `${connection}/test`;
}

export function assistant(page: Page) {
  return page.getByRole("region", { name: "Home Assistant", exact: true });
}

export async function noOverflow(page: Page, dialog?: Locator) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  if (dialog) expect(await dialog.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
}

async function manualSetup(page: Page) {
  const card = assistant(page);
  const address = card.getByRole("textbox", { name: "Home Assistant URL" });
  await address.fill(manualUrl);
  const categories = page.getByRole("navigation", { name: "Settings categories" });
  await categories.getByRole("link", { name: "Filament" }).press("Enter");
  await expect(card).toBeHidden();
  await categories.getByRole("link", { name: "General" }).press("Enter");
  await expect(address).toHaveValue(manualUrl);
  await address.press("Tab");
  const token = card.getByLabel("Access token", { exact: true });
  await expect(token).toBeFocused();
  await token.fill("fixture-dryer");
  await card.getByRole("button", { name: "Test and save" }).press("Enter");
  await expect(card.getByText("Connected", { exact: true })).toBeVisible();
  await expect(token).toHaveCount(0);
  await expect(card).not.toContainText(manualUrl);
  const saved = await page.request.get(connection);
  expect(await saved.json()).toMatchObject({ url: manualUrl, token_saved: true, status: { state: "connected" } });
  expect(await saved.text()).not.toContain("fixture-dryer");
}

async function link(
  page: Page,
  bundled: boolean,
  prefix: string,
  code: string,
  device: "probe" | "meter",
): Promise<Binding> {
  const opener = assistant(page).getByRole("button", { name: "Add sensor" });
  await expect(opener).toBeEnabled();
  await noOverflow(page);
  await opener.press("Enter");
  const picker = page.getByRole("dialog", { name: "Find a Home Assistant device" });
  await expect(picker).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(opener).toBeFocused();
  await page.keyboard.press("Enter");
  if (bundled) await picker.getByRole("button", { name: "Place sensor" }).press("Enter");
  else await expect(picker.getByRole("button", { name: /smart plug/i })).toHaveCount(0);
  const search = picker.getByRole("searchbox", { name: "Search devices" });
  await search.fill(device);
  await search.press("Tab");
  await expect(picker.getByRole("button", { name: device === "probe" ? /Dryer probe/ : /Wall meter/ })).toBeFocused();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Choose compatible entities" });
  const add = dialog.getByRole("button", { name: "Add sensor", exact: true });
  await dialog.getByRole("combobox", { name: "Link to place" }).selectOption(code);
  const { humidity, temperature, power, energy } = entities;
  if (device === "probe") {
    await dialog.getByRole("combobox", { name: /Humidity/ }).selectOption(humidity);
    await expect(add).toBeEnabled();
    await dialog.getByRole("combobox", { name: /Temperature/ }).selectOption(temperature);
  } else {
    await dialog.getByRole("combobox", { name: /Live power/ }).selectOption(power);
    await expect(add).toBeEnabled();
    await dialog.getByRole("combobox", { name: /Cumulative energy/ }).selectOption(energy);
  }
  await expect(dialog.getByRole("combobox", { name: /Plug state/ })).toHaveCount(0);
  await noOverflow(page, dialog);
  const [response] = await Promise.all([
    page.waitForResponse((r) => r.url().endsWith(`${prefix}${climate}/${code}`) && r.request().method() === "PUT", {
      timeout: 10_000,
    }),
    add.press("Enter"),
  ]);
  expect(response.status()).toBe(200);
  const binding = await response.json();
  expect(binding).toMatchObject({
    place: code,
    device_id: device,
    entities: device === "probe" ? { humidity, temperature } : { power, energy },
    revision: expect.any(String),
    source_id: expect.any(String),
  });
  await expect(dialog).toBeHidden();
  await expect(assistant(page)).toContainText(dryer);
  return binding;
}

async function measurements(list: Locator, humidity: string) {
  for (const value of [humidity, "46 °C", "187 W", "12.5 kWh"]) {
    await expect(list.getByText(value, { exact: true })).toBeVisible();
  }
  await expect(list.getByRole("listitem")).toHaveCount(4);
}

export async function dryerReadings(page: Page, prefix: string, humidity: string) {
  await page.goto(`${prefix}/filament/places`);
  const card = page.getByRole("region", { name: dryer });
  await measurements(card.getByRole("list", { name: "External climate" }), humidity);
  await noOverflow(page);
}

export async function configureDetection(page: Page, place: string, prefix = "") {
  const path = `${prefix}${automatic}/${place}`;
  const detection = async () => (await page.request.get(path)).json();
  expect(await detection()).toMatchObject({ power_linked: true, config: null, sessions: [] });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`${prefix}/filament/places/${place}`);
  const manage = page.getByRole("button", { name: "Manage", exact: true });
  await manage.press("Enter");
  const dialog = page.getByRole("dialog");
  const off = dialog.getByRole("button", { name: "Automatic detection · Off" });
  await expect(off).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(manage).toBeFocused();
  await page.keyboard.press("Enter");
  await off.press("Enter");
  await dialog.getByRole("button", { name: "Turn on detection" }).press("Enter");
  const start = dialog.getByLabel("Start at or above (W)");
  await start.fill(String(thresholds.start_watts));
  await noOverflow(page, dialog);
  await start.press("Tab");
  const confirm = dialog.getByLabel("Confirm start after (seconds)");
  await expect(confirm).toBeFocused();
  await confirm.fill(String(thresholds.start_seconds));
  await dialog.getByLabel("Standby at or below (W)").fill(String(thresholds.standby_watts));
  await dialog.getByLabel("Confirm finish after (seconds)").fill(String(thresholds.stop_seconds));
  await dialog.getByRole("button", { name: "Save detection" }).press("Enter");
  await expect(dialog).toBeHidden();
  expect(await detection()).toMatchObject({ config: thresholds, sessions: [] });
}

export async function monitorDryer(page: Page, binding: Binding, role: "guest" | "member", prefix = "") {
  const { place, revision, device_id, device_name, source, source_id } = binding;
  const detection = `${prefix}${automatic}/${place}`;
  expect(await (await page.request.get(detection)).json()).toMatchObject({ power_linked: true });
  expect((await page.request.put(detection, { data: thresholds })).status()).toBe(403);
  expect((await page.request.delete(detection)).status()).toBe(403);
  const target = `${prefix}${climate}/${place}?revision=${revision}`;
  const data = { device_id, device_name, source, source_id, entities: { humidity: entities.humidity } };
  expect((await page.request.put(target, { data })).status()).toBe(403);
  expect((await page.request.delete(target)).status()).toBe(403);
  const denied = role === "guest" ? 401 : 403;
  const discovery = await page.request.get(`${prefix}${connection}/devices`, { maxRedirects: 0 });
  expect(discovery.status()).toBe(denied);
  if (!prefix) {
    expect((await page.request.get(connection, { maxRedirects: 0 })).status()).toBe(denied);
    expect((await page.request.put(connection, { data: { url: manualUrl } })).status()).toBe(denied);
  }
  const mixed = { entities: [entities.humidity, "sensor.room_temperature"] };
  expect((await page.request.post(prefix + readings, { data: mixed })).status()).toBe(403);
  const snapshot = await page.request.post(prefix + readings, { data: { entities: Object.values(entities) } });
  expect(await snapshot.json()).toMatchObject({
    source: "",
    source_id,
    readings: { [entities.power]: { state: "187" } },
  });
  const saved = await (await page.request.get(prefix + climate)).json();
  expect(saved.bindings).toContainEqual(expect.objectContaining({ place, source: "", device_id: "", device_name: "" }));
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`${prefix}/filament/places/${place}`);
  await expect(page.getByRole("heading", { level: 1, name: dryer })).toBeVisible();
  await measurements(page.getByRole("list", { name: "External climate" }), "41% RH");
  await expect(page.getByRole("button", { name: "Manage", exact: true })).toHaveCount(0);
  await noOverflow(page);
}

// Rotate a credential without changing the source. Only one of the two
// credentials can see the humidity reading; neither changes the other roles.
async function rotate(page: Page, binding: Binding, missing: boolean) {
  const token = missing ? "fixture-dryer-missing" : "fixture-dryer";
  const saved = await page.request.put(connection, { data: { url: manualUrl, token } });
  expect(await saved.json()).toMatchObject({ status: { state: "connected" } });
  const snapshot = await page.request.post(readings, { data: { entities: [entities.humidity] } });
  expect(await snapshot.json()).toMatchObject({ source_id: binding.source_id });
  await dryerReadings(page, "", missing ? "Unavailable" : "41% RH");
}

export async function replaceSource(page: Page, binding: Binding) {
  const { place, revision, device_id, device_name, source, source_id } = binding;
  // Even switching back to the original URL must not revive an old mapping.
  for (const url of [`${manualUrl}/replacement`, manualUrl]) {
    const saved = await page.request.put(connection, { data: { url, token: "fixture-dryer" } });
    expect(saved.status()).toBe(200);
    const discovery = await (await page.request.get(`${connection}/devices`)).json();
    expect(discovery.source).toBe(url);
    expect(discovery.source_id).not.toBe(source_id);
  }
  const stale = await page.request.put(`${climate}/${place}?revision=${revision}`, {
    data: { device_id, device_name, source, source_id, entities: binding.entities },
  });
  expect(stale.status()).toBe(409);
  expect(await stale.json()).toMatchObject({ code: "home_assistant_source_changed" });
  await page.goto(`/filament/places/${place}`);
  const list = page.getByRole("list", { name: "External climate" });
  await expect(list.getByText("Unavailable", { exact: true })).toHaveCount(4);
}

async function removeManual(page: Page) {
  const { revision, url } = await (await page.request.get(connection)).json();
  if (!revision) return;
  expect([manualUrl, `${manualUrl}/replacement`]).toContain(url);
  expect((await page.request.delete(`${connection}?revision=${revision}`)).status()).toBe(204);
}

export async function withDryer<T>(page: Page, host: Host, check: (binding: Binding) => Promise<T>) {
  const prefix = typeof host === "string" ? "" : host.prefix;
  const created = await page.request.post(prefix + places, { data: { kind: "dryer", name: dryer } });
  expect(created.status()).toBe(201);
  const { code } = await created.json();
  try {
    await page.goto(`${prefix}/settings`);
    if (!prefix) await test.step("save the optional connection in General", () => manualSetup(page));
    await page.setViewportSize({ width: 390, height: 844 });
    const binding = await test.step("link a probe and a separate meter to the dryer", async () => {
      const probe = await link(page, host === "bundled", prefix, code, "probe");
      await link(page, host === "bundled", prefix, code, "meter");
      return probe;
    });
    await page.setViewportSize({ width: 1280, height: 900 });
    await dryerReadings(page, prefix, "41% RH");
    if (!prefix) {
      await test.step("lose only humidity and recover on the same source", async () => {
        await rotate(page, binding, true);
        await rotate(page, binding, false);
      });
      await test.step("configure and disable automatic detection on a phone", async () => {
        await configureDetection(page, code);
        expect((await page.request.delete(`${automatic}/${code}`)).status()).toBe(204);
        await page.setViewportSize({ width: 1280, height: 900 });
      });
    }
    return await check(binding);
  } finally {
    // Deleting this empty place also deletes its binding. Unlink before
    // removing the connection, including when an assertion failed mid-test.
    expect((await page.request.delete(`${prefix}${places}/${code}`)).status()).toBe(204);
    if (!prefix) await removeManual(page);
  }
}

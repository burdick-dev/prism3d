import { type Browser, expect, type Page } from "@playwright/test";
import { ownerSandbox, restrictToOwner, test } from "./owner-session";
import { connectPrinter, printerProtocol } from "./printers-protocol";

async function printerState(page: Page) {
  const answer = await page.request.get(`${printerProtocol()}/printer/objects/query?print_stats`, {
    headers: { "X-Api-Key": "controls-fixture" },
  });
  expect(answer.status()).toBe(200);
  return (await answer.json()).result.status.print_stats.state;
}

async function guestCannotPause(browser: Browser) {
  const { baseURL } = ownerSandbox();
  const guest = await browser.newPage({ baseURL, storageState: { cookies: [], origins: [] } });
  try {
    await restrictToOwner(guest.context());
    await guest.goto("/");
    expect(await (await guest.request.get("/api/session/permissions")).json()).toEqual({ role: "guest" });
    const card = guest.getByRole("article").filter({ has: guest.getByRole("heading", { name: "Lit", exact: true }) });
    await expect(card.getByText("bracket.gcode", { exact: true })).toBeVisible();
    await expect(card.getByRole("button", { name: "Pause" })).toHaveCount(0);
    const printers = await (await guest.request.get("/api/printers")).json();
    const printer = printers.find((entry: { name: string }) => entry.name === "Lit");
    expect(printer).toMatchObject({ id: expect.any(String), status: "connected", job_state: "printing" });
    const refused = await guest.request.post(`/api/printers/${printer.id}/controls`, {
      data: { control: "pause", automatic: false },
    });
    expect(refused.status()).toBe(401);
    expect(await printerState(guest)).toBe("printing");
  } finally {
    await guest.close();
  }
}

test("a Guest cannot pause; an Admin pauses, resumes, lights, stops and clears the plate", async ({
  browser,
  page,
}) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Add printer" }).first().click();
  await page.getByLabel("Printer name").fill("Lit");
  await page.getByLabel("Address").fill("127.0.0.1:9090");
  await page.getByLabel("API key").fill("controls-fixture");
  const created = await connectPrinter(page);
  expect(created.status()).toBe(201);
  const card = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "Lit", exact: true }) });

  const pause = card.getByRole("button", { name: "Pause" });
  await expect(pause).toBeEnabled();
  await guestCannotPause(browser);
  // Keyboard focus, so its tooltip shows: over to Stop and back. Stop always follows Pause in the
  // job actions, while the card above them still fills in as the printer's first reports arrive,
  // so a step back from Pause could land on a control that then appears in between.
  await pause.focus();
  await page.keyboard.press("Tab");
  await expect(card.getByRole("button", { name: "Stop" })).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await expect(pause).toBeFocused();
  await expect(card.getByRole("tooltip", { name: "Pause print" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(card.getByRole("tooltip")).toBeHidden();
  await expect(pause).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(card.getByRole("button", { name: "Resume" })).toBeVisible();
  expect(await printerState(page)).toBe("paused");
  await card.getByRole("button", { name: "Resume" }).click();
  await expect(pause).toBeVisible();

  await page.setViewportSize({ width: 390, height: 844 });
  const stop = card.getByRole("button", { name: "Stop" });
  const light = card.getByRole("switch", { name: "Light on Lit" });
  for (const control of [pause, stop, light]) {
    const rect = await control.boundingBox();
    expect(rect?.width).toBeGreaterThanOrEqual(44);
    expect(rect?.height).toBeGreaterThanOrEqual(44);
    expect(rect && rect.x >= 0 && rect.x + rect.width <= 390).toBe(true);
  }
  // A phone still spells the control out.
  await expect(stop.getByText("Stop", { exact: true })).toBeVisible();
  await expect(light).toHaveAttribute("aria-checked", "false");
  await light.click();
  await expect(light).toHaveAttribute("aria-checked", "true");

  await card.getByRole("button", { name: "Stop" }).click();
  const dialog = page.getByRole("alertdialog", { name: "Stop the print on Lit?" });
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(card.getByRole("button", { name: "Stop" })).toBeFocused();
  await card.getByRole("button", { name: "Stop" }).click();
  await dialog.getByRole("button", { name: "Stop print" }).click();
  await expect(card.getByText("Stopped", { exact: true })).toBeVisible();
  await expect(card.getByRole("button", { name: "Stop" })).toHaveCount(0);

  await card.getByRole("button", { name: "Plate cleared" }).click();
  await expect(card.getByText("Idle", { exact: true })).toBeVisible();
  await expect(card.getByRole("button", { name: "Plate cleared" })).toHaveCount(0);
});

test("a heater's panel opens beside its tile, stays inside the window, and is a sheet on a phone", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Add printer" }).first().click();
  await page.getByRole("combobox", { name: "Model" }).click();
  await page.getByRole("option", { name: /Snapmaker U1/ }).click();
  await page.getByLabel("Printer name").fill("Idle");
  await page.getByLabel("Address").fill("127.0.0.1:9090");
  await page.getByLabel("API key").fill("idle-token");
  await page.getByRole("button", { name: "Connect" }).click();
  const card = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "Idle", exact: true }) });
  const tile = card.getByRole("button", { name: /^T1/ });
  const setter = page.getByRole("dialog", { name: "T1" });
  const box = async (element: typeof tile) => {
    const found = await element.boundingBox();
    if (!found) throw new Error("not on screen");
    return found;
  };

  // A window tall enough to leave room under the tile.
  const size = page.viewportSize();
  if (!size) throw new Error("no viewport");
  await page.setViewportSize({ width: size.width, height: 2000 });
  await tile.click();
  const below = await box(setter);
  const under = await box(tile);
  expect(below.y).toBeGreaterThanOrEqual(under.y + under.height);
  // The graph shows what the printer service has read since it started watching the printer.
  const history = setter.getByRole("region", { name: "History" });
  await expect(history.getByRole("button", { name: "24 h" })).toHaveAttribute("aria-pressed", "true");
  const latest = history.getByRole("definition").first();
  await expect.poll(async () => Number.parseFloat((await latest.textContent()) ?? "")).toBe(25);
  await expect(history.locator("path.printers-history-reading, circle.printers-history-lone").first()).toBeVisible();
  // Set temperature is folded under it. Its refusal reads as a note, not as another tile.
  // Opening the fold shows the setter straight away, with no second Set temperature row.
  await setter.getByText("Details and Set temperature").click();
  await expect(setter.getByRole("button", { name: "Set temperature", exact: true })).toHaveCount(0);
  await setter.getByLabel("Temperature in degrees").fill("999");
  await setter.getByRole("button", { name: "Heat to 999°" }).click();
  await expect(setter.getByRole("alert")).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
  await page.keyboard.press("Escape");
  await expect(setter).toHaveCount(0);

  // With no room under the tile, it opens over it, and its top stays in the window.
  await page.setViewportSize({ width: size.width, height: Math.ceil(under.y + under.height + 24) });
  const tileNow = await box(tile);
  await tile.click();
  const above = await box(setter);
  expect(above.y + above.height).toBeLessThanOrEqual(tileNow.y);
  expect(above.y).toBeGreaterThanOrEqual(0);

  // Given room under the tile again, it moves back there.
  await page.setViewportSize({ width: size.width, height: 2000 });
  await expect(async () => {
    expect((await box(setter)).y).toBeGreaterThanOrEqual((await box(tile)).y);
  }).toPass();

  // Narrowed to a phone while open, it becomes a sheet across the bottom of the window, and
  // pressing above it closes it. Opened on a phone, it is a sheet from the start.
  await page.setViewportSize({ width: 390, height: 844 });
  for (const opened of [false, true]) {
    if (opened) await tile.click();
    await expect(async () => {
      const sheet = await box(setter);
      expect(Math.round(sheet.x)).toBe(0);
      expect(Math.round(sheet.width)).toBe(390);
      expect(Math.round(sheet.y + sheet.height)).toBe(844);
    }).toPass();
    await page.mouse.click(195, 40);
    await expect(setter).toHaveCount(0);
  }
});

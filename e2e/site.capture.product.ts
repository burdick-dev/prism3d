import { join } from "node:path";
import { expect, type Page, type Route } from "@playwright/test";
import { addSlotPrinter } from "./workshop-spool";

const VIEWPORTS = {
  desk: { width: 1066, height: 800 },
  phone: { width: 390, height: 800 },
} as const;
const SPOOLS = [
  { color: "Ocean", hex: "#2880AE", grams: 450, code: "U42W7" },
  { color: "Pine", hex: "#297D68", grams: 785, code: "K2F6N" },
  { color: "Tangerine", hex: "#FF8800", grams: 920, code: "WRDF2" },
] as const;
const SHELF = "/api/filament/spools";

async function seed(page: Page) {
  const printers = await page.request.get("/api/printers");
  expect(printers.status()).toBe(200);
  expect(await printers.json()).toEqual([]);
  const printing = await page.request.post("/api/printers", {
    data: { name: "Atlas", model: "snapmaker-u1", address: "127.0.0.1:9090", token: "sandbox-token" },
  });
  expect(printing.status()).toBe(201);
  await addSlotPrinter(page, "Luna");
  // The shelf lists spools in creation order.
  for (const { color, hex, grams } of SPOOLS) {
    const added = await page.request.post(SHELF, {
      data: {
        custom: {
          from: null,
          values: {
            brand: "Workshop",
            "filament.name": "Matte",
            "filament.material": "PLA",
            "color.name": color,
            "color.hex": hex,
          },
        },
        bought_as: "spool",
        size: { weight: 1000, diameter: 1.75, refill: false },
        starting_weight_grams: 1000,
        remaining_weight_grams: grams,
      },
    });
    expect(added.status()).toBe(201);
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

// Filament assigns random codes on creation. Supply only those labels as fixtures
// in the list response; keep the real inventory, order, weights and colors.
async function shelfWithFixedCodes(page: Page) {
  const response = await page.request.get(SHELF);
  expect(response.status()).toBe(200);
  const shelf: unknown = await response.json();
  if (!isRecord(shelf) || !Array.isArray(shelf["groups"])) {
    throw new Error("Expected the Filament shelf");
  }
  expect(shelf["groups"]).toHaveLength(1);
  const group: unknown = shelf["groups"][0];
  if (!isRecord(group) || !Array.isArray(group["spools"])) {
    throw new Error("Expected the Workshop Matte group");
  }
  expect(group["spools"]).toHaveLength(SPOOLS.length);
  for (const [index, { color, grams, code }] of SPOOLS.entries()) {
    const spool: unknown = group["spools"][index];
    if (!isRecord(spool) || typeof spool["code"] !== "string") {
      throw new Error(`Expected a spool code for ${color}`);
    }
    expect(spool).toMatchObject({ color: { name: color }, remaining_grams: grams });
    spool["code"] = code;
  }
  return shelf;
}

async function capturePrinters(page: Page, path: (name: string) => string) {
  // Reflow the loaded fleet for both captures. Painting the cards while their
  // details arrive can change the antialiasing of the rounded corners.
  await page.setViewportSize(VIEWPORTS.phone);
  await page.goto("/");
  const cards = page.getByRole("article");
  await expect(cards).toHaveCount(2);
  // The details arrive after the printer summaries.
  for (const [index, name] of ["Atlas", "Luna"].entries()) {
    const card = cards.nth(index);
    await expect(card).toHaveAccessibleName(name);
    await expect(card.getByRole("region", { name: "Job", exact: true })).toHaveAttribute(
      "data-state",
      name === "Atlas" ? "printing" : "idle",
    );
    await expect(card.getByRole("button", { name: "Ext 1 PLA", exact: true })).toBeVisible();
  }
  const atlas = cards.first();
  await expect(atlas.getByText("bracket.gcode", { exact: true })).toBeVisible();
  await expect(atlas.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "40");
  await page.evaluate(() => document.fonts.ready);
  for (const [size, viewport] of Object.entries(VIEWPORTS)) {
    await page.setViewportSize(viewport);
    // The previous card screenshot may have scrolled it into view.
    await page.evaluate(() => window.scrollTo(0, 0));
    await page.screenshot({ path: path(`printers-${size}`), animations: "disabled" });
    await atlas.screenshot({ path: path(`detail-${size}`), animations: "disabled" });
  }
}

async function captureSpools(page: Page, desk: string, phone: string) {
  await page.setViewportSize(VIEWPORTS.desk);
  await page.goto("/filament/spools");
  const group = page.getByRole("region", { name: "Workshop Matte", exact: true });
  const rows = group.getByRole("listitem");
  await expect(rows).toHaveCount(SPOOLS.length);
  for (const [index, { color, code }] of SPOOLS.entries()) {
    const link = rows.nth(index).getByRole("link", { name: color, exact: true });
    await expect(link).toHaveAttribute("href", `/filament/spools/${code}`);
  }
  await page.evaluate(() => document.fonts.ready);
  await group.screenshot({ path: desk, animations: "disabled" });
  // Reflow the loaded shelf. On a cold phone load Chromium sometimes
  // antialiases the same rounded corner differently between captures.
  await page.setViewportSize(VIEWPORTS.phone);
  await group.screenshot({ path: phone, animations: "disabled" });
}

/** Use a fresh signed-in browser context: the printer's finish estimate uses its local clock. */
export async function captureProduct(page: Page, output: string): Promise<void> {
  await seed(page);
  const shelf = await shelfWithFixedCodes(page);
  const serveShelf = (route: Route) =>
    route.request().method() === "GET" ? route.fulfill({ json: shelf }) : route.fallback();
  await page.clock.setFixedTime(await page.evaluate(() => new Date(2026, 0, 12, 19, 2).getTime()));
  await page.route(SHELF, serveShelf);
  try {
    for (const colorScheme of ["light", "dark"] as const) {
      const path = (name: string) => join(output, `${name}-${colorScheme}.png`);
      await page.emulateMedia({ colorScheme });
      await capturePrinters(page, path);
      await captureSpools(page, path("spools-desk"), path("spools-phone"));
    }
  } finally {
    await page.unroute(SHELF, serveShelf);
  }
}

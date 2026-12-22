import { expect, type Page } from "@playwright/test";

export const slotPrinter = "Spool test U1";
export const slotSpoolColor = "Tangerine sample";
export const slotWeight = 800;

export async function addSlotPrinter(page: Page, name = slotPrinter) {
  const added = await page.request.post("/api/printers", {
    data: { name, model: "snapmaker-u1", address: "127.0.0.1:9090", token: "idle-token" },
  });
  expect(added.status()).toBe(201);
  const body: unknown = await added.json();
  if (!body || typeof body !== "object" || !("id" in body) || typeof body.id !== "string") {
    throw new Error("The added sandbox printer did not return an id");
  }
  return body.id;
}

export async function addSlotSpool(page: Page, printer: string) {
  const place = await printerSlotPlace(page, printer);
  const added = await page.request.post("/api/filament/spools", {
    data: {
      custom: {
        from: null,
        values: {
          brand: "Fixture",
          "filament.name": "Matte",
          "filament.material": "PLA",
          "color.name": slotSpoolColor,
          "color.hex": "#FF8800",
        },
      },
      bought_as: "spool",
      size: { weight: 1000, diameter: 1.75, refill: false },
      starting_weight_grams: 1000,
      remaining_weight_grams: slotWeight,
      place,
    },
  });
  expect(added.status()).toBe(201);
  const body: unknown = await added.json();
  if (!body || typeof body !== "object" || !("spools" in body) || !Array.isArray(body.spools)) {
    throw new Error("The added sandbox spool did not return a spool list");
  }
  const spool: unknown = body.spools[0];
  if (!spool || typeof spool !== "object" || !("code" in spool) || typeof spool.code !== "string") {
    throw new Error("The added sandbox spool did not return a code");
  }
  return { code: spool.code, path: `/filament/spools/${spool.code}` };
}

async function printerSlotPlace(page: Page, printer: string) {
  // The fixture reports loaded PLA in Ext 1. Its place exists after the printer's first poll.
  let code: string | undefined;
  await expect
    .poll(
      async () => {
        const answer = await page.request.get("/api/filament/printer-slot", {
          params: { printer, holder: "external:1" },
        });
        expect(answer.status()).toBe(200);
        const body: unknown = await answer.json();
        const place = body && typeof body === "object" && "place" in body ? body.place : null;
        if (place && typeof place === "object" && "code" in place && typeof place.code === "string") {
          code = place.code;
        }
        return code !== undefined;
      },
      { message: "Filament discovered the fixture printer's loaded slot" },
    )
    .toBe(true);
  if (!code) throw new Error("The fixture slot did not return a place code");
  return code;
}

export async function openSlotDetails(page: Page, name = slotPrinter) {
  const card = page.getByRole("article", { name, exact: true });
  await expect(card).toBeVisible();
  await card.getByRole("button", { name: "Ext 1 PLA", exact: true }).click();
  return card.getByRole("region", { name: "Filament in External 1", exact: true });
}

import { join } from "node:path";
import { expect, type Page, test } from "@playwright/test";
import { signIn } from "./sign-in";
import { addSlotPrinter } from "./workshop-spool";

async function seed(page: Page) {
  await signIn(page);
  await expect(page.getByRole("heading", { name: "No printers yet" })).toBeVisible();
  const printing = await page.request.post("/api/printers", {
    data: { name: "Atlas", model: "snapmaker-u1", address: "127.0.0.1:9090", token: "sandbox-token" },
  });
  expect(printing.status()).toBe(201);
  await addSlotPrinter(page, "Luna");
  for (const [color, hex, grams] of [
    ["Ocean", "#2880AE", 450],
    ["Pine", "#297D68", 785],
    ["Tangerine", "#FF8800", 920],
  ] as const) {
    const added = await page.request.post("/api/filament/spools", {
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

test("capture the product page from the packaged workshop", async ({ page }, info) => {
  await seed(page);
  for (const width of [1066, 390]) {
    await page.setViewportSize({ width, height: 800 });
    for (const colorScheme of ["light", "dark"] as const) {
      const path = (name: string) =>
        join(info.project.outputDir, "product", `${name}-${width === 390 ? "phone" : "desk"}-${colorScheme}.png`);
      await page.emulateMedia({ colorScheme });
      await page.goto("/");
      const card = page.getByRole("article", { name: "Atlas" });
      await expect(card.getByText("bracket.gcode")).toBeVisible();
      // The detail elements load after the summaries. Wait for both cards to settle.
      for (const printer of [card, page.getByRole("article", { name: "Luna" })]) {
        await expect(printer.getByRole("button", { name: "Ext 1 PLA" })).toBeVisible();
      }
      await page.evaluate(() => document.fonts.ready);
      await page.screenshot({ path: path("printers") });
      await card.screenshot({ path: path("detail") });
      await page.goto("/filament/spools");
      const group = page.getByRole("region", { name: "Workshop Matte" });
      await expect(group.getByRole("listitem")).toHaveCount(3);
      await page.evaluate(() => document.fonts.ready);
      await group.screenshot({ path: path("spools") });
    }
  }
});

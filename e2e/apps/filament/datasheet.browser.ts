import { expect, type Locator, test } from "@playwright/test";
import { noSheet, sparseSheet } from "../../../apps/filament/web/src/catalog/__tests__/datasheet-fixture";
import { emptyStock, fixture, json } from "./api";

async function fits(container: Locator) {
  await expect(container).toBeInViewport();
  const { scroll, client } = await container.evaluate(({ scrollWidth, clientWidth }) => ({
    scroll: scrollWidth,
    client: clientWidth,
  }));
  expect(scroll).toBe(client);
}

for (const viewport of [
  { width: 1568, height: 1024, name: "desktop" },
  { width: 390, height: 844, name: "phone" },
]) {
  test.describe(viewport.name, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height } });

    test("the sparse maker table and its separate reference block fit the datasheet", async ({ context, page }) => {
      const id = sparseSheet.filament.id;
      await fixture(context, {
        [`GET /api/filament/catalog/filaments/${id}`]: json(sparseSheet),
        "GET /api/filament/spools": json(emptyStock),
      });
      await page.goto(`/filament/catalog/${id}`);
      const sheet = page.getByRole("region", { name: "Datasheet" });
      const results = sheet.getByRole("table").filter({ has: page.getByRole("columnheader", { name: "Printed X–Y" }) });
      const references = sheet.getByRole("region", { name: "Material type references" });
      await results.scrollIntoViewIfNeeded();
      await fits(results);
      await fits(sheet);
      await expect(results.getByRole("columnheader", { name: "Other" })).toBeInViewport();
      await references.scrollIntoViewIfNeeded();
      await fits(references);
      await expect(references).toHaveCSS("border-top-style", "dashed");
      await expect(sheet.getByRole("link", { name: "Data sheet" })).toHaveAttribute(
        "href",
        "https://example.test/maker/sheet.pdf",
      );
    });

    test("the reference-only datasheet fits without a maker PDF or result table", async ({ context, page }) => {
      const id = noSheet.filament.id;
      await fixture(context, {
        [`GET /api/filament/catalog/filaments/${id}`]: json(noSheet),
        "GET /api/filament/spools": json(emptyStock),
      });
      await page.goto(`/filament/catalog/${id}`);
      const sheet = page.getByRole("region", { name: "Datasheet" });
      const references = sheet.getByRole("region", { name: "Material type references" });
      await references.scrollIntoViewIfNeeded();
      await fits(references);
      await fits(sheet);
      await expect(sheet.getByRole("link", { name: "Data sheet" })).toHaveCount(0);
      await expect(sheet.getByRole("table")).toHaveCount(0);
    });
  });
}

import { readFile } from "node:fs/promises";
import { expect, type Locator, type Page } from "@playwright/test";
import { openCatalogSpoolForm, saveCatalogSpool } from "./filament-inventory";
import { expectLabelPreview, libraryLabel } from "./label-files";

/** Prepare the Library label in the signed-in, disposable Workshop. */
export async function captureLibraryLabel(page: Page): Promise<Locator> {
  await page.setViewportSize({ width: 1066, height: 900 });
  await page.emulateMedia({ colorScheme: "light" });
  await openCatalogSpoolForm(page, "Bambu Green");
  const code = await saveCatalogSpool(page);
  const { card, preview, fileType, download } = libraryLabel(page);
  await expectLabelPreview(preview);

  // Don't publish a stale example if the packaged catalog changes the printed values.
  const details = await page.request.get(`/api/filament/spools/${code}/details`);
  await expect(details).toBeOK();
  expect(await details.json()).toMatchObject({
    values: {
      brand: "Bambu Lab",
      color: { name: "Bambu Green", hex: "#00AE42" },
      filament: {
        material: "PLA",
        name: "PLA Basic",
        nozzle: { min: 190, max: 230 },
        bed: { min: 35, max: 45 },
        drying: { temperature: 50, hours: 8 },
        chamber: { min: 25, max: 45 },
      },
    },
  });

  // The service encodes both the random spool code and the sandbox's OIDC port.
  // Only the preview is a fixture: the 320 × 240 PNG from filament::label::render
  // with Label::for_spool("K7Q2M", Some(&values), None, Choices::SPOOL,
  // "https://workshop.example/filament/s/K7Q2M".into()) and Format::Png.
  const bitmap = await readFile(new URL("./fixtures/library-label.png", import.meta.url));
  const previewUrl = `/api/filament/labels/spools/${code}.png*`;
  await page.route(previewUrl, (route) => route.fulfill({ contentType: "image/png", body: bitmap }));
  const [image] = await Promise.all([page.waitForResponse(previewUrl), page.reload()]);
  expect((await image.body()).equals(bitmap)).toBe(true);
  await preview.evaluate((image: HTMLImageElement) => image.decode());
  await fileType.selectOption({ label: "PDF" });
  await fileType.blur();
  await expect(fileType).toHaveValue("pdf");
  await expect(card.getByRole("combobox", { name: "RGB" })).toHaveValue("hex");
  for (const [index, value] of ["nozzle", "bed", "dry", "chamber"].entries()) {
    await expect(card.getByRole("combobox", { name: `Slot ${index + 1}` })).toHaveValue(value);
  }
  await expect(card.getByRole("link", { name: "View" })).toBeVisible();
  await expect(download).toBeVisible();
  await page.evaluate(() => document.fonts.ready);
  // Reflow the fully loaded card so Chromium paints the rounded controls in one pass.
  await page.setViewportSize({ width: 1280, height: 1600 });
  return card;
}

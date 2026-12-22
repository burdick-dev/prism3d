import { expect, test } from "@playwright/test";
import { setUpWorkshop, setupCode } from "./sign-in";
import { workshopPlacement } from "./workshop-placements";
import { addSlotPrinter, openSlotDetails, slotPrinter } from "./workshop-spool";

test("a Workshop without Filament keeps printer slot details without calling Filament", async ({ page }) => {
  const filamentRequests: string[] = [];
  page.on("request", (request) => {
    const { pathname } = new URL(request.url());
    if (pathname === "/filament" || pathname.startsWith("/filament/") || pathname.startsWith("/api/filament/")) {
      filamentRequests.push(pathname);
    }
  });

  await setUpWorkshop(page, setupCode());
  const placement = await workshopPlacement(page);
  expect(placement.installed).toEqual(["printers"]);
  expect(placement.filamentAsset).toBeUndefined();
  await addSlotPrinter(page);
  await page.reload();

  const details = await openSlotDetails(page);
  await expect(details.getByLabel("Filament not installed", { exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: slotPrinter, exact: true })).toBeVisible();
  await expect(details.getByRole("link", { name: "Open spool →", exact: true })).toHaveCount(0);
  expect(filamentRequests).toEqual([]);
});

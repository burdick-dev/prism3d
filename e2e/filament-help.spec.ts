import { expect, test } from "@playwright/test";
import { onlyAppOrigin } from "./help-network";
import { signIn } from "./sign-in";

test("Workshop Help follows a refill from the catalog to the installed holder and drying guides", async ({ page }) => {
  await signIn(page);
  const check = await onlyAppOrigin(page);
  await page.goto("/help/filament/add-spool");
  const article = page.getByRole("article");
  await article.locator('a[href="/help/filament/weight"]').click();
  const holder = "/help/filament/places#put-a-refill-on-a-reusable-spool";
  await article.locator(`a[href="${holder}"]`).click();
  await expect(page).toHaveURL(holder);
  await expect(article.locator("h2#put-a-refill-on-a-reusable-spool")).toBeInViewport();
  await article.locator('a[href="/help/filament/drying"]').click();
  await expect(page).toHaveURL("/help/filament/drying");
  await expect(article.locator('a[href="/help/filament/places#add-a-storage-place"]')).toBeVisible();
  check();
});

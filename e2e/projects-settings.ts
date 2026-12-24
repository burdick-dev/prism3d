import { expect, type Page } from "@playwright/test";

export async function openDiscoverSettings(page: Page) {
  await page.getByRole("link", { name: "Open Library settings" }).click();
  await expect(page).toHaveURL("/settings?category=projects");
  await expect(page.getByRole("heading", { name: "Search providers" })).toBeVisible();
}

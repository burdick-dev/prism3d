import { expect, type Page } from "@playwright/test";
import { required } from "./required";

/** Opens the first Bambu Lab Basic PLA's first color and starts adding a spool of it. */
export async function openCatalogSpoolForm(page: Page): Promise<{ color: string; colorPage: string }> {
  await page.goto("/filament/catalog?q=bambu+basic&material=PLA");
  await page.getByRole("listitem").first().getByRole("heading", { level: 2 }).getByRole("link").click();
  const tile = page.getByRole("region", { name: "Colors" }).getByRole("link").first();
  const color = required((await tile.textContent())?.trim(), "the first catalog color");
  await tile.click();
  await expect(page.getByRole("heading", { level: 1, name: color, exact: true })).toBeVisible();
  const colorPage = page.url();
  await page.getByRole("link", { name: "Add a spool", exact: true }).click();
  return { color, colorPage };
}

export async function saveCatalogSpool(page: Page): Promise<string> {
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page).toHaveURL(/\/filament\/spools\/[A-HJKMNP-Z2-9]{5}$/);
  return required(new URL(page.url()).pathname.split("/").at(-1), "the saved spool code");
}

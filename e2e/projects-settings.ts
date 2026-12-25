import { expect, type Page } from "@playwright/test";

export async function openDiscoverSettings(page: Page) {
  await page.getByRole("link", { name: "Open Library settings" }).click();
  await expect(page).toHaveURL("/settings?category=projects");
  await expect(page.getByRole("heading", { name: "Search providers" })).toBeVisible();
}

export async function addDiscoverCommunity(page: Page, name: string, domain: string) {
  const add = page.getByRole("button", { name: "Add community", exact: true });
  const form = page.locator("form").filter({ has: add });
  await form.getByRole("textbox", { name: "Name", exact: true }).fill(name);
  await form.getByRole("textbox", { name: "Domain", exact: true }).fill(domain);
  await add.click();
  const remove = page.getByRole("button", { name: `Remove ${name}`, exact: true });
  await expect(remove).toBeVisible();
  return remove;
}

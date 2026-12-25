import { expect, type Page } from "@playwright/test";

export async function expectProductionPlaceholder(page: Page) {
  const production = page.locator("production-page");
  await expect(production.getByRole("heading", { name: "Production", exact: true })).toBeVisible();
  await expect(production.getByRole("heading", { name: "Production is on its way" })).toBeVisible();
  await expect(production.locator("button, a, input")).toHaveCount(0);
  return production;
}

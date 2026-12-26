import { expect, test } from "@playwright/test";
import { onlyAppOrigin } from "./help-network";
import { expectSettingsEditor } from "./settings-card";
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

test("Filament card help preserves the client draft and returns to the Spoolman allowlist", async ({ page }) => {
  await page.setViewportSize({ width: 1356, height: 844 });
  await signIn(page);
  const check = await onlyAppOrigin(page);
  await page.goto("/settings?category=filament");
  const clients = page.getByRole("region", { name: "Filament API clients" });
  await clients.getByRole("button", { name: "Register a client" }).click();
  const name = clients.getByRole("textbox", { name: "Name" });
  await expectSettingsEditor(clients, name, 20);
  await name.fill("Bench scale");
  await clients.getByRole("button", { name: "Learn more" }).press("Enter");
  const panel = page.getByRole("dialog", { name: "Help" });
  const open = panel.getByRole("link", { name: "Open in Help" });
  await expect(open).toHaveAttribute("href", "/help/filament/api-clients");
  await expect(panel.getByRole("article")).toBeVisible();
  await expect(name).toHaveValue("Bench scale");
  await expectSettingsEditor(clients, name, 16);
  const spoolman = page.getByRole("region", { name: "Spoolman-compatible API" });
  await spoolman.getByRole("button", { name: "Learn more" }).press("Enter");
  await expect(open).toHaveAttribute("href", "/help/filament/spoolman-access");
  await open.click();
  await page.getByRole("link", { name: "Open Settings →" }).click();
  await expect(spoolman).toBeFocused();
  check();
});

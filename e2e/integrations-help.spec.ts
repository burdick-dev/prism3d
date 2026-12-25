import { expect, test } from "@playwright/test";
import { onlyAppOrigin } from "./help-network";
import { signIn } from "./sign-in";

test("MyMiniFactory setup opens the installed Projects section inside Settings", async ({ page }) => {
  await signIn(page);
  const check = await onlyAppOrigin(page);
  await page.goto("/settings#connected-accounts");
  const account = page.getByRole("group", { name: "MyMiniFactory" });
  await account.getByRole("button", { name: "Open the setup guide" }).click();
  const panel = page.getByRole("dialog", { name: "Help" });
  await expect(panel.getByRole("link", { name: "Open in Help" })).toHaveAttribute(
    "href",
    "/help/projects/model-communities#enable-myminifactory-as-an-operator",
  );
  await expect(panel.locator("#enable-myminifactory-as-an-operator")).toBeInViewport();
  check();
});

test("Workshop Help links Home Assistant setup to Filament's installed Spoolman instructions", async ({ page }) => {
  await signIn(page);
  const check = await onlyAppOrigin(page);
  const article = page.getByRole("article");
  await page.goto("/help/filament/places");
  await article.locator('a[href="/help/settings/home-assistant-devices#match-a-reading-to-a-place"]').click();
  await expect(article.locator("#match-a-reading-to-a-place")).toBeInViewport();
  const address = "/help/filament/spoolman-clients#home-assistant";
  await article.locator(`a[href="${address}"]`).click();
  await expect(page).toHaveURL(address);
  await expect(article.locator("#home-assistant")).toBeInViewport();
  check();
});

test("a phone can follow invoice privacy guidance to the installed AI provider settings help", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await signIn(page);
  const check = await onlyAppOrigin(page);
  await page.goto("/help/filament/add-spool");
  const article = page.getByRole("article");
  await article.locator('a[href="/help/filament/invoice-models"]').click();
  await expect(article.getByRole("note")).toBeVisible();
  await article.locator('a[href="/help/settings/ai-providers#who-can-use-a-connection"]').click();
  await expect(article.locator("#who-can-use-a-connection")).toBeInViewport();
  check();
});

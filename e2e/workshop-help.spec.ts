import { expect, test } from "@playwright/test";
import { onlyAppOrigin } from "./help-network";
import { checkSettingsGuides } from "./settings-guides";
import { signIn } from "./sign-in";

test("General opens installed HTTPS and Tailscale guidance without leaving Settings", async ({ page }) => {
  await signIn(page);
  await page.goto("/settings");
  await checkSettingsGuides(page);
  await expect(page.getByRole("switch", { name: "Require sign-in" })).toBeChecked();
});

test("first sign-in Help leads to the installed Settings article and its policy switch without internet", async ({
  page,
}) => {
  await signIn(page);
  const check = await onlyAppOrigin(page);
  await page.goto("/help");
  await page.getByRole("searchbox").fill("setup code");
  await page.getByRole("link", { name: "Sign in for the first time · General" }).click();
  await expect(page).toHaveURL("/help/help/first-sign-in");
  await page.getByRole("article").getByRole("link", { name: "Require sign-in" }).click();
  await expect(page).toHaveURL("/help/settings/sign-in");
  await page.getByRole("link", { name: "Open Settings →" }).click();
  await expect(page).toHaveURL("/settings#sign-in");
  await expect(page.getByRole("switch", { name: "Require sign-in" })).toBeChecked();
  check();
});

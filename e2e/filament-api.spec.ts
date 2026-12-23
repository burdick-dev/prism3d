import { expect, test } from "@playwright/test";
import { signIn } from "./sign-in";

test("a client registered in Settings shows its secret once and can be revoked there", async ({ page }) => {
  await signIn(page);
  await page.goto("/settings?category=filament");
  const section = page.getByRole("region", { name: "Filament API clients" });
  await section.getByRole("button", { name: "Register a client" }).click();
  const name = `Kitchen scale ${Date.now()}`;
  await section.getByRole("textbox", { name: "Name" }).fill(name);
  await section.getByRole("checkbox", { name: "Condition: write" }).check();
  await section.getByRole("button", { name: "Register", exact: true }).click();

  const shown = section.getByRole("status");
  for (const value of ["client id", "secret", "token address"]) {
    await expect(shown.getByRole("button", { name: `Copy ${value}`, exact: true })).toBeVisible();
  }
  const tokenAddress = new URL("/api/filament/v1/token", page.url()).href;
  await expect(shown.getByText(tokenAddress, { exact: true })).toBeVisible();
  await section.getByRole("button", { name: "Done" }).click();
  await expect(shown).toHaveCount(0);

  await section.getByRole("button", { name: `Revoke ${name}` }).click();
  await page
    .getByRole("alertdialog", { name: `Revoke ${name}?` })
    .getByRole("button", { name: "Revoke" })
    .click();
  await expect(section.getByRole("button", { name: `Revoke ${name}` })).toHaveCount(0);
});

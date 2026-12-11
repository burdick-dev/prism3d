import { expect, type Page } from "@playwright/test";

/** Turns on Require sign-in if it is off, signs in through the sandbox issuer, and opens the workshop. */
export async function signIn(page: Page) {
  await page.goto("/settings");
  await expect(page.getByText("Sandbox")).toBeVisible();
  const requireSignIn = page.getByRole("switch", { name: "Require sign-in" });
  if (!(await requireSignIn.isChecked())) {
    await requireSignIn.click();
    await expect(requireSignIn).toBeChecked();
  }
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
}

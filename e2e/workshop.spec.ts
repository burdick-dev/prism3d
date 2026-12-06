import { expect, test, type Page } from "@playwright/test";

async function signIn(page: Page) {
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

test("a person signs in", async ({ page }) => {
  await signIn(page);
  await expect(page.getByRole("heading", { name: "No printers yet" })).toBeVisible();
});

test("a person adds a printer", async ({ page }) => {
  await signIn(page);
  await page.getByRole("button", { name: "Add printer" }).first().click();
  await page.getByLabel("Name").fill("U1");
  await page.getByLabel("Address").fill("127.0.0.1:9090");
  await page.getByLabel("API key").fill("sandbox-token");
  await page.getByRole("button", { name: "Connect" }).click();
  await expect(page.getByRole("heading", { name: "U1" })).toBeVisible();
});

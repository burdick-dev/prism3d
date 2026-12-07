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
  await page.getByRole("combobox", { name: "Printer model" }).click();
  await page.getByRole("option", { name: /Snapmaker U1/ }).click();
  await expect(page.getByRole("combobox", { name: "Printer model" })).toContainText("Snapmaker U1");
  await page.getByLabel("Printer name").fill("U1");
  await page.getByLabel("Address").fill("127.0.0.1:9090");
  await page.getByLabel("API key").fill("sandbox-token");
  await page.getByRole("button", { name: "Connect" }).click();
  const card = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "U1" }) });
  await expect(card).toBeVisible();
  await expect(card.getByText("Enclosed four-toolhead")).toBeVisible();
  for (const tool of ["T1", "T2", "T3", "T4", "Bed", "Chamber"]) {
    await expect(card.getByText(tool, { exact: true })).toBeVisible();
  }
  await expect(card.getByText("Active", { exact: true })).toBeVisible();
  await expect(card.getByText("PLA")).toBeVisible();
});

test("a person edits a printer and then removes it", async ({ page }) => {
  await signIn(page);
  await page.getByRole("button", { name: "Add printer" }).first().click();
  await page.getByLabel("Printer name").fill("Shelf");
  await page.getByLabel("Address").fill("127.0.0.1:9090");
  await page.getByLabel("API key").fill("sandbox-token");
  await page.getByRole("button", { name: "Connect" }).click();
  await expect(page.getByRole("heading", { name: "Shelf", exact: true })).toBeVisible();

  await page.getByRole("button", { name: "Actions for Shelf" }).click();
  await page.getByRole("button", { name: "Edit printer" }).click();
  await expect(page.getByRole("heading", { name: "Edit printer" })).toBeVisible();
  await expect(page.getByLabel("API key")).toHaveAttribute("placeholder", "A key is saved");
  await page.getByRole("combobox", { name: "Printer model" }).click();
  await page.getByRole("option", { name: /Other Moonraker printer/ }).click();
  await page.getByLabel("Printer name").fill("Spare");
  await page.getByRole("button", { name: "Save changes" }).click();

  const card = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "Spare", exact: true }) });
  await expect(card).toBeVisible();
  await expect(card.getByText("Moonraker printer", { exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Shelf", exact: true })).toHaveCount(0);

  await page.getByRole("button", { name: "Actions for Spare" }).click();
  await page.getByRole("button", { name: "Remove printer" }).click();
  const dialog = page.getByRole("alertdialog", { name: "Remove Spare?" });
  await expect(dialog).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(card).toBeVisible();
  await expect(page.getByRole("button", { name: "Actions for Spare" })).toBeFocused();

  await page.getByRole("button", { name: "Actions for Spare" }).click();
  await page.getByRole("button", { name: "Remove printer" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Remove printer" }).click();
  await expect(page.getByRole("heading", { name: "Spare", exact: true })).toHaveCount(0);
});

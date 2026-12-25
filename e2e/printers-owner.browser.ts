import { expect } from "@playwright/test";
import { test } from "./owner-session";
import { connectPrinter } from "./printers-protocol";

test("a refused key saves no printer; correcting it connects and restores the running job on reload", async ({
  page,
}) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Add printer" }).first().click();
  await page.getByRole("combobox", { name: "Model" }).click();
  await page.getByRole("option", { name: /Snapmaker U1/ }).click();
  await expect(page.getByRole("combobox", { name: "Model" }).getByText("Snapmaker U1", { exact: true })).toBeVisible();
  await page.getByLabel("Printer name").fill("U1");
  await page.getByLabel("Address").fill("127.0.0.1:9090");
  await page.getByLabel("API key").fill("rejected-fixture");
  const response = await connectPrinter(page);
  expect(response.status()).toBe(422);
  expect(await response.json()).toEqual({ error: "token_refused" });
  await expect(page.getByRole("alert")).toHaveAttribute("data-error", "keyRefused");
  expect(await (await page.request.get("/api/printers")).json()).not.toContainEqual(
    expect.objectContaining({ name: "U1" }),
  );
  await page.getByLabel("API key").fill("sandbox-token");
  expect((await connectPrinter(page)).status()).toBe(201);
  const card = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "U1" }) });
  await expect(card).toBeVisible();
  await expect(card.getByText("Snapmaker U1", { exact: true })).toBeVisible();
  for (const tool of ["T1", "T2", "T3", "T4", "Bed", "Chamber"]) {
    await expect(card.getByText(tool, { exact: true })).toBeVisible();
  }
  await expect(card.getByText(/^active/)).toBeVisible();
  await expect(card.getByText("PLA", { exact: true })).toBeVisible();
  await page.reload();
  await expect(card.getByText("bracket.gcode", { exact: true })).toBeVisible();
  await expect(card.getByRole("button", { name: "Pause" })).toBeEnabled();

  // On a phone the card is compact, and each temperature tile's label is still whole.
  await page.setViewportSize({ width: 390, height: 844 });
  for (const tool of ["T1", "T2", "T3", "T4", "Bed", "Chamber"]) {
    const label = card.getByText(tool, { exact: true });
    expect(await label.evaluate((node) => node.scrollWidth > node.clientWidth)).toBe(false);
  }
});

test("a person edits a printer and then removes it", async ({ page }) => {
  await page.goto("/");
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
  await page.getByRole("combobox", { name: "Model" }).click();
  await page.getByRole("option", { name: /Other Moonraker printer/ }).click();
  await page.getByLabel("Printer name").fill("Spare");
  await page.getByRole("button", { name: "Save changes" }).click();

  const card = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "Spare", exact: true }) });
  await expect(card).toBeVisible();
  await expect(card.getByText("Other Moonraker printer", { exact: true })).toBeVisible();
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

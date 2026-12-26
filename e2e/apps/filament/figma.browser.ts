import { expect, test } from "@playwright/test";
import { places } from "../../../apps/filament/web/src/places/__tests__/answers";
import { verifyBudget } from "../figma/check";
import { checkControls, pointerStates } from "../figma/controls";
import { emptyStock, fixture, json } from "./api";

test("empty inventory links to the catalog with a Figma chip", async ({ context, page }) => {
  await fixture(context, { "GET /api/filament/spools": json(emptyStock) });
  await page.goto("/filament/spools?printers=api");
  await checkControls(page, "filament-my-spools", {
    chip: [page.getByRole("link", { name: "Find a filament in the catalog to add one" })],
  });
});

test("an interrupted press releases the pointer without submitting or toggling the place form", async ({
  context,
  page,
}) => {
  await fixture(context, { "GET /api/filament/places": json(places) });
  await page.goto("/filament/places");
  await page.getByRole("button", { name: "Add a place" }).click();
  const dialog = page.getByRole("dialog", { name: "Add a place" });
  const submit = dialog.getByRole("button", { name: "Add place" });
  const checkbox = dialog.getByRole("checkbox", { name: "Divide into columns and rows" });
  const failure = new Error("Interrupted measurement");
  for (const control of [submit, checkbox, dialog.getByRole("textbox", { name: "Name" })]) {
    await expect(
      pointerStates(control, async (state) => {
        if (state === "pressed") throw failure;
      }),
    ).rejects.toBe(failure);
    expect(await control.evaluate((node) => node.matches(":hover, :active"))).toBe(false);
  }
  await expect(checkbox).not.toBeChecked();
  await checkbox.click();
  await expect(checkbox).toBeChecked();
});

test("Filament place controls match the Figma components", async ({ context, page }) => {
  await fixture(context, { "GET /api/filament/places": json(places) });
  await page.goto("/filament/places");

  // The shelf's inline action looks like a link but is a native button.
  await checkControls(page, "filament-places", {
    text: page.getByRole("region", { name: "Shelf A" }).getByRole("button", { name: "Edit", exact: true }),
  });

  await page.getByRole("button", { name: "Add a place" }).click();
  const dialog = page.getByRole("dialog", { name: "Add a place" });
  const name = dialog.getByRole("textbox", { name: "Name" });
  await expect(name).toHaveCSS("width", "582px");
  // The sheet leaves the master Field's 320px between its 16px insets and 1px borders.
  await page.setViewportSize({ width: 354, height: 900 });
  await expect(name).toHaveCSS("width", "320px");
  await checkControls(page, "filament-place-form", {
    primary: dialog.getByRole("button", { name: "Add place" }),
    secondary: dialog.getByRole("button", { name: "Cancel" }),
    field: name,
    checkbox: dialog.getByRole("checkbox", { name: "Divide into columns and rows" }),
    chip: [
      dialog.getByRole("button", { name: "Cabinet", pressed: false }),
      dialog.getByRole("button", { name: "Shelf", pressed: true }),
    ],
  });
});

test("Filament agrees with the Figma difference budget", verifyBudget);

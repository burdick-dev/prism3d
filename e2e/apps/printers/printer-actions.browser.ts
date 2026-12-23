import { expect, type Page, test } from "@playwright/test";
import type { PrinterModel } from "../../../apps/printers/web/src/fleet-data/printers";
import { card, listPath, printer, snapmaker, workshopApi } from "./workshop-fixture";

const other: PrinterModel = {
  id: "generic-moonraker",
  name: "Other Moonraker printer",
  description: "A printer that uses Moonraker",
  protocol: "moonraker",
  drawing: "single",
};

test("Add keeps a refused draft on screen and displays the connected printer after retry", async ({ page }) => {
  const u1 = printer("atlas", "Atlas", {
    toolheads: ["T1", "T2", "T3", "T4"].map((label) => ({
      label,
      temperature: 150,
      target: null,
      active: label === "T1",
    })),
    chamber_temp: 40,
    slots: [{ index: 1, loaded: true, material: "PLA", color: null }],
  });
  let accepted = false;
  await workshopApi(page, () => (accepted ? [u1] : []), { models: [snapmaker, other] });
  await page.route(listPath, (route) => {
    if (route.request().method() !== "POST") return route.fallback();
    const body: unknown = route.request().postDataJSON();
    if (
      !body ||
      typeof body !== "object" ||
      !("token" in body) ||
      body.token !== "accepted-test-key" ||
      !("name" in body) ||
      body.name !== "Atlas" ||
      !("model" in body) ||
      body.model !== "snapmaker-u1"
    ) {
      return route.fulfill({ status: 422, json: { error: "token_refused" } });
    }
    accepted = true;
    return route.fulfill({ status: 201, json: { id: u1.id } });
  });
  await page.goto("/");
  await page.getByRole("button", { name: "Add printer", exact: true }).first().click();
  const model = page.getByRole("combobox", { name: "Model" });
  await model.click();
  await page.getByRole("option", { name: /^Snapmaker U1/ }).click();
  await expect(model.getByText("Snapmaker U1", { exact: true })).toBeVisible();
  const name = page.getByLabel("Printer name");
  await name.fill("Atlas");
  await page.getByLabel("Address", { exact: true }).fill("printer.example");
  const key = page.getByLabel("API key");
  await key.fill("refused-test-key");
  await page.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(page.getByRole("alert")).toHaveAttribute("data-error", "keyRefused");
  await expect(name).toHaveValue("Atlas");
  await expect(card(page, "Atlas")).toHaveCount(0);

  await key.fill("accepted-test-key");
  await page.getByRole("button", { name: "Connect", exact: true }).click();
  const atlas = card(page, "Atlas");
  await expect(atlas.getByText("Snapmaker U1", { exact: true })).toBeVisible();
  await expect(atlas.getByText("PLA", { exact: true })).toBeVisible();
  await page.setViewportSize({ width: 390, height: 844 });
  for (const title of ["T1", "T2", "T3", "T4", "Bed", "Chamber"]) {
    const label = atlas.getByText(title, { exact: true });
    await expect(label).toBeVisible();
    expect(await label.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
  }
});

async function openAction(page: Page, name: string, action: string) {
  await card(page, name)
    .getByRole("button", { name: `Actions for ${name}` })
    .click();
  await page.getByRole("button", { name: action, exact: true }).click();
}

test("an existing printer can be renamed and moved to another model without exposing its saved key", async ({
  page,
}) => {
  let saved = printer("atlas", "Atlas", { has_token: true });
  await workshopApi(page, () => [saved], { models: [snapmaker, other] });
  await page.route("**/api/printers/atlas", (route) => {
    const draft: unknown = route.request().postDataJSON();
    if (
      route.request().method() !== "POST" ||
      !draft ||
      typeof draft !== "object" ||
      !("name" in draft) ||
      draft.name !== "Spare" ||
      !("model" in draft) ||
      draft.model !== other.id
    ) {
      return route.fulfill({ status: 422 });
    }
    saved = { ...saved, name: draft.name, model: other };
    return route.fulfill({ status: 204 });
  });
  await page.goto("/");
  await openAction(page, "Atlas", "Edit printer");
  await expect(page.getByRole("heading", { name: "Edit printer" })).toBeVisible();
  await expect(page.getByLabel("API key")).toHaveValue("");
  await expect(page.getByLabel("API key")).toHaveAttribute("placeholder", "A key is saved");
  await page.getByRole("combobox", { name: "Model" }).click();
  await page.getByRole("option", { name: /^Other Moonraker printer/ }).click();
  await page.getByLabel("Printer name").fill("Spare");
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(card(page, "Spare").getByText("Other Moonraker printer", { exact: true })).toBeVisible();
  await expect(card(page, "Atlas")).toHaveCount(0);
});

test("Escape keeps the printer and restores focus; confirming removal takes its card off the fleet", async ({
  page,
}) => {
  let removed = false;
  await workshopApi(page, () => (removed ? [] : [printer("atlas", "Atlas")]));
  await page.route("**/api/printers/atlas", (route) => {
    if (route.request().method() !== "DELETE") return route.fallback();
    removed = true;
    return route.fulfill({ status: 204 });
  });
  await page.goto("/");
  await openAction(page, "Atlas", "Remove printer");
  const confirm = page.getByRole("alertdialog", { name: "Remove Atlas?" });
  await expect(confirm).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(confirm).toHaveCount(0);
  await expect(card(page, "Atlas")).toBeVisible();
  await expect(card(page, "Atlas").getByRole("button", { name: "Actions for Atlas" })).toBeFocused();
  await openAction(page, "Atlas", "Remove printer");
  await confirm.getByRole("button", { name: "Remove printer" }).click();
  await expect(card(page, "Atlas")).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "No printers yet" })).toBeVisible();
});

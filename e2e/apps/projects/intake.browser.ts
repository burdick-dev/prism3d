import { expect, type Page } from "@playwright/test";
import { zipSync } from "fflate";
import { answerDestinations, test } from "./fixtures";

const mesh = {
  name: "Bracket.obj",
  mimeType: "model/obj",
  buffer: Buffer.from("v 0 0 0\r\nv 2 0 0\r\nv 0 2 0\r\nf 1 2 3\r\n"),
};
const step = {
  name: "bracket.step",
  mimeType: "application/octet-stream",
  buffer: Buffer.from("ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n"),
};
const pin = { name: "pin.scad", mimeType: "text/plain", buffer: Buffer.from("cylinder(h=8, r=1);\n") };

async function reviewCredit(page: Page, file: string, credit: Record<string, string>) {
  const row = page.getByRole("group", { name: file, exact: true });
  await row.getByText("Edit details", { exact: true }).click();
  for (const [label, value] of Object.entries(credit)) {
    const field = row.getByRole("textbox", { name: label, exact: true });
    await field.fill(value);
    await expect(field).toHaveValue(value);
  }
}

async function openIntake(page: Page) {
  await answerDestinations(page);
  await page.goto("/library");
  const add = page.getByRole("link", { name: "Add to Library", exact: true });
  await expect(add).toHaveAttribute("href", "/library/import");
  await add.click();
  await expect(page).toHaveURL("/library/import");
  await expect(page.getByRole("heading", { name: "Add to Library", exact: true })).toBeVisible();
  return page.getByLabel("Choose files", { exact: true });
}

test("a phone reviews several local files with a separate initial-file choice before uploading", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const input = await openIntake(page);
  await expect(input).toHaveJSProperty("multiple", true);
  await input.setInputFiles([mesh, step, pin]);
  await expect(page.getByRole("heading", { name: "Save files to Library" })).toBeVisible();
  const initial = page.getByRole("combobox", { name: "Initial file" });
  await initial.selectOption({ label: "bracket.step" });
  await expect(initial.getByRole("option", { selected: true })).toHaveAccessibleName("bracket.step");
  for (const file of [mesh, step, pin]) {
    await expect(page.getByRole("group", { name: file.name, exact: true })).toBeVisible();
  }
  await reviewCredit(page, step.name, {
    Creator: "Bracket designer",
    "Original listing URL": "https://models.example.test/bracket",
    License: "CC BY 4.0",
  });
  await reviewCredit(page, mesh.name, {
    Creator: "Mesh artist",
    "Original listing URL": "https://models.example.test/remix",
    License: "Personal use",
  });
  await expect(page.getByRole("button", { name: "Save to Library" })).toBeEnabled();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  // The fixture treats any write before explicit confirmation as an unexpected request.
});

test("dropping a ZIP gives same-name members independent review and attribution fields", async ({ page }) => {
  await openIntake(page);
  await page.getByRole("group", { name: "Design files", exact: true }).drop({
    files: {
      name: "bundle.zip",
      mimeType: "application/zip",
      buffer: Buffer.from(zipSync({ "narrow/bracket.step": step.buffer, "wide/bracket.step": step.buffer })),
    },
  });
  const narrow = page.getByRole("group", { name: "narrow/bracket.step", exact: true });
  const wide = page.getByRole("group", { name: "wide/bracket.step", exact: true });
  await narrow.getByText("Edit details", { exact: true }).click();
  await wide.getByText("Edit details", { exact: true }).click();
  await narrow.getByRole("textbox", { name: "Creator", exact: true }).fill("Narrow design author");
  await wide.getByRole("textbox", { name: "Creator", exact: true }).fill("Wide design author");
  await page.getByRole("combobox", { name: "Initial file" }).selectOption({ label: "wide/bracket.step" });
  await expect(narrow.getByRole("textbox", { name: "Creator", exact: true })).toHaveValue("Narrow design author");
  await expect(wide.getByRole("textbox", { name: "Creator", exact: true })).toHaveValue("Wide design author");
});

test("a single local design is ready to save without an initial-file choice or listing", async ({ page }) => {
  const input = await openIntake(page);
  await input.setInputFiles(pin);
  await expect(page.getByRole("heading", { name: "Save to Library", exact: true })).toBeVisible();
  await expect(page.getByRole("group", { name: "pin.scad", exact: true })).toBeVisible();
  await expect(page.getByRole("combobox", { name: "Initial file" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Save to Library" })).toBeEnabled();
});

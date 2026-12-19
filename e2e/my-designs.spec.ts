import { expect, type Page, test } from "@playwright/test";
import { signIn } from "./sign-in";

const workspace = "/projects/workspace";

async function add(page: Page, title: string) {
  await page.getByRole("button", { name: "Add a design" }).click();
  await page.getByRole("button", { name: "Write an idea" }).click();
  await page.getByLabel("Title", { exact: true }).fill(title);
  await page.getByLabel("Private note").fill("Measure twice");
  await page.getByRole("button", { name: "Save idea" }).click();
  await expect(page.getByRole("heading", { name: title, level: 1 })).toBeVisible();
}

test("a phone idea survives reload, keyboard reordering and completion without a project", async ({ page }) => {
  await signIn(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(workspace);
  const first = "Bench hook";
  const second = "Spool bracket";
  const back = page.getByRole("button", { name: "Back to My Designs" });
  await add(page, first);
  await back.click();
  await add(page, second);
  await page.getByRole("button", { name: "Edit details" }).click();
  await page.getByLabel("Priority").selectOption("high");
  await page.getByLabel("Stage").selectOption("ready");
  await page.getByLabel("Material").fill("PETG");
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByText("PETG", { exact: false })).toBeVisible();
  await back.click();
  await page.reload();
  const list = page.getByRole("article");
  await expect(list.first()).toContainText(first);
  const card = page.getByRole("article", { name: second });
  await expect(card).toContainText("High");
  await expect(card).toContainText("Ready");
  const move = card.getByRole("button", { name: "Reorder" });
  await move.press("Enter");
  await expect(page.getByText("Position 2 of 2", { exact: false })).toBeVisible();
  await page.keyboard.press("ArrowUp");
  await page.getByRole("button", { name: "Done" }).click();
  await expect(list.first()).toContainText(second);
  await expect(move).toBeFocused();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await card.getByRole("button", { name: "Resume" }).click();
  await page.getByRole("button", { name: "Complete" }).click();
  await expect(page.getByRole("heading", { name: "Complete this design?" })).toBeVisible();
  await page.getByRole("button", { name: "Complete" }).click();
  await expect(card).toContainText("Completed");
  await card.getByRole("button", { name: "View details" }).click();
  await page.getByRole("button", { name: "Reopen" }).click();
  await expect(card).toContainText("Measure twice");
  for (const name of [first, second]) {
    const entry = page.getByRole("article", { name });
    await entry.getByRole("button", { name: "Resume" }).click();
    await page.getByRole("button", { name: "Remove" }).click();
    await expect(page.getByRole("heading", { name: "Remove from My Designs?" })).toBeVisible();
    await page.getByRole("button", { name: "Remove" }).click();
    await expect(page.getByRole("heading", { name: "Workspace" })).toBeVisible();
    await expect(entry).toHaveCount(0);
  }
});

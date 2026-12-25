import { readFile } from "node:fs/promises";
import { expect, type Page } from "@playwright/test";
import { test } from "./owner-session";

const workspace = "/workspace";

async function importHook(page: Page) {
  const original = await readFile(new URL("./fixtures/inbox/hook.3mf", import.meta.url));
  await page.goto("/projects/library/import?source=listing");
  await page.getByLabel("3MF file", { exact: true }).setInputFiles({
    name: "reference.3mf",
    mimeType: "model/3mf",
    buffer: original,
  });
  await page.getByLabel("Project name", { exact: true }).fill("Handoff prototype");
  await page.getByLabel("Original listing URL", { exact: true }).fill("https://models.example.test/hook");
  await page.getByRole("button", { name: "Save project" }).click();
  await expect(page.getByRole("heading", { name: "Handoff prototype", exact: true })).toBeVisible();
  return original;
}

/** What a design points at in Library, as the facts its Selection lists: a name, a file and revision, a size. */
function selection(page: Page) {
  const listed = page.getByRole("region", { name: "Selection" }).getByRole("paragraph");
  return async () => ((await listed.textContent()) ?? "").split(" · ");
}

async function add(page: Page, title: string) {
  await page.getByRole("button", { name: "Add a design" }).click();
  await page.getByRole("button", { name: "Write an idea" }).click();
  await page.getByLabel("Title", { exact: true }).fill(title);
  await page.getByLabel("Private note").fill("Measure twice");
  await page.getByRole("button", { name: "Save idea" }).click();
  await expect(page.getByRole("heading", { name: title, level: 1 })).toBeVisible();
}

async function removeDesign(page: Page) {
  const remove = page.getByRole("button", { name: "Remove", exact: true });
  await remove.click();
  await expect(page.getByRole("heading", { name: "Remove from My Designs?" })).toBeVisible();
  await remove.click();
  await expect(page.getByRole("heading", { name: "Workspace" })).toBeVisible();
}

test("a phone idea survives reload, keyboard reordering and completion without a project", async ({ page }) => {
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
  await expect(list.first()).toHaveAccessibleName(first);
  const card = page.getByRole("article", { name: second });
  const move = card.getByRole("button", { name: "Reorder" });
  await move.press("Enter");
  await expect(page.getByText("Position 2 of 2", { exact: false })).toBeVisible();
  await page.keyboard.press("ArrowUp");
  await page.getByRole("button", { name: "Done" }).click();
  await expect(list.first()).toHaveAccessibleName(second);
  await expect(move).toBeFocused();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await card.getByRole("button", { name: "Resume" }).click();
  await page.getByRole("button", { name: "Edit details" }).click();
  await expect(page.getByLabel("Priority")).toHaveValue("high");
  await expect(page.getByLabel("Stage")).toHaveValue("ready");
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await page.getByRole("button", { name: "Complete" }).click();
  await expect(page.getByRole("heading", { name: "Complete this design?" })).toBeVisible();
  await page.getByRole("button", { name: "Complete" }).click();
  // A completed design is no longer resumed or reordered; it is only viewed.
  await expect(card.getByRole("button", { name: "Resume" })).toHaveCount(0);
  await expect(move).toHaveCount(0);
  await card.getByRole("button", { name: "View details" }).click();
  await page.getByRole("button", { name: "Reopen" }).click();
  await expect(card.getByText("Measure twice", { exact: true })).toBeVisible();
  for (const name of [first, second]) {
    const entry = page.getByRole("article", { name });
    await entry.getByRole("button", { name: "Resume" }).click();
    await removeDesign(page);
    await expect(entry).toHaveCount(0);
  }
});

test("Library handoff returns to the saved revision after a later save and checks access again", async ({ page }) => {
  const original = await importHook(page);
  const project = page.url();
  const click = (name: string) => page.getByRole("button", { name, exact: true }).click();
  const addLink = page.getByRole("link", { name: "Add to My Designs" });
  await addLink.press("Enter");
  await click("Cancel");
  await expect(addLink).toBeFocused();
  await page.setViewportSize({ width: 390, height: 844 });
  await addLink.click();
  await click("File revision");
  const [revision] = await page.getByRole("combobox", { name: "File revision" }).selectOption({ index: 1 });
  if (!revision) throw new Error("Missing revision ID for the selected file");
  const path = new URL(project).pathname;
  const target = `${path}#revision-${revision}`;
  await expect.poll(selection(page)).toContainEqual("reference.3mf, revision 1");
  await page.getByLabel("Design title").fill("Check first fit");
  await page.getByLabel("Private note").fill("Keep this size");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await click("Add to My Designs");
  const open = page.getByRole("link", { name: "Open project" });
  await expect(open).toHaveAttribute("href", target);
  await click("My Designs");
  await page.goto(project);
  await click("Save revision from reference.3mf, revision 1");
  const dialog = page.getByRole("dialog", { name: "Save revision" });
  await dialog.getByLabel("Project file", { exact: true }).setInputFiles({
    name: "second.3mf",
    mimeType: "model/3mf",
    buffer: original,
  });
  await dialog.getByRole("button", { name: "Save revision", exact: true }).click();
  await expect(page.getByRole("group", { name: "second.3mf, revision 2", exact: true })).toBeVisible();
  const api = `/api/projects${path}`;
  const history = await page.request.get(`${api}/files`);
  expect(history.status()).toBe(200);
  expect(await history.json()).toMatchObject({
    files: [{ revisions: [{ id: revision }, { parent_revision_id: revision }] }],
  });
  await page.goto(workspace);
  const card = page.getByRole("article", { name: "Check first fit" });
  await expect(card).toBeVisible();
  await page.reload();
  await card.getByRole("button", { name: "Resume" }).click();
  await expect.poll(selection(page)).toContainEqual("reference.3mf, revision 1");
  await expect(open).toHaveAttribute("href", target);
  await open.click();
  await expect(page).toHaveURL(target);
  await expect(page.getByRole("group", { name: "reference.3mf, revision 1", exact: true })).toBeFocused();
  await page.goBack();
  await expect(open).toBeFocused();
  await click("Back to My Designs");
  // Simulate membership loss between visits; do not reuse the prior project or file labels.
  await page.route(api, (route) => route.fulfill({ status: 404 }));
  await card.getByRole("button", { name: "Resume" }).click();
  await expect(page.getByText("Reference unavailable")).toBeVisible();
  await expect(open).toHaveCount(0);
  await expect(page.getByText(/reference\.3mf|Handoff prototype/)).toHaveCount(0);
  await expect(page.getByText("Keep this size", { exact: false })).toBeVisible();
  await removeDesign(page);
});

test("a model and a named snapshot reopen at their own Library selections", async ({ page }) => {
  await importHook(page);
  const click = (name: string) => page.getByRole("button", { name, exact: true }).click();
  await click("Snapshots");
  await page.getByLabel("Snapshot name").fill("Initial hook");
  await click("Create snapshot");
  await expect(page.getByRole("heading", { name: "Initial hook" })).toBeVisible();
  await page.getByRole("link", { name: "Add to My Designs" }).click();
  await click("Snapshot");
  await page.getByRole("combobox", { name: "Snapshot" }).selectOption({ label: "Initial hook" });
  await expect.poll(selection(page)).toContainEqual("reference.3mf, revision 1");
  await page.getByLabel("Design title").fill("Frozen fit");
  await click("Add to My Designs");
  const open = page.getByRole("link", { name: "Open project" });
  await open.click();
  const snapshot = page.getByRole("heading", { name: "Initial hook" });
  await expect(snapshot).toBeFocused();
  await page.reload();
  await expect(snapshot).toBeFocused();
  await page.goto(workspace);
  await page.getByRole("article", { name: "Frozen fit" }).getByRole("button", { name: "Resume" }).click();
  await click("Change reference");
  await click("Model");
  await page.getByRole("combobox", { name: "Model" }).selectOption({ index: 1 });
  await click("Save reference");
  await expect(open).toHaveAttribute("href", /#model-/);
  await open.click();
  await expect(page.getByRole("region", { name: "Model 1", exact: true })).toBeFocused();
  await page.goto(workspace);
  await page.getByRole("article", { name: "Frozen fit" }).getByRole("button", { name: "Resume" }).click();
  await removeDesign(page);
});

import { expect, test } from "@playwright/test";
import { onlyAppOrigin } from "./help-network";
import { importClip } from "./projects-owner-files";
import { signIn } from "./sign-in";

test("a missing revision in the Workshop still lets the reader consult Library Help offline", async ({ page }) => {
  await signIn(page);
  const check = await onlyAppOrigin(page);
  await importClip(page, "clip.3mf", "Cable clip");
  await page.goto(`${page.url()}#revision-missing`);
  const files = page.getByRole("region", { name: "Files", exact: true });
  await expect(files.getByRole("alert")).toHaveAttribute("data-error", "revision_unavailable");
  await expect(files.getByRole("group", { name: "clip.3mf, revision 1", exact: true })).toBeVisible();

  await page.getByRole("complementary").getByRole("link", { name: "Help", exact: true }).click();
  await page.getByRole("searchbox").fill("Search projects");
  await page.getByRole("link", { name: "Find a saved project · Library" }).click();
  const article = page.getByRole("article");
  await article.locator('a[href="/help/projects/revisions"]').click();
  await expect(page).toHaveURL("/help/projects/revisions");
  const map = article.getByRole("figure").getByRole("img");
  await expect(map).toBeVisible();
  await map.evaluate((image: HTMLImageElement) => image.decode());
  check();
});

for (const path of ["/library", "/library/import"]) {
  test(`missing storage at ${path} opens bundled setup and returns an Admin to the right card`, async ({ page }) => {
    await signIn(page);
    const check = await onlyAppOrigin(page);
    await page.route("**/api/projects/library", (route) =>
      route.fulfill({ json: { storage_configured: false, projects: [] } }),
    );
    await page.goto(path);
    const setup = page.getByRole("link", { name: "Set up Library" });
    await expect(setup).toHaveAttribute("href", "/help/projects/storage-locations");
    await setup.press("Enter");
    await page.getByRole("link", { name: "Open Settings →" }).click();
    const storage = page.getByRole("region", { name: "Storage locations" });
    await expect(storage).toBeFocused();
    await expect(storage.getByRole("group", { name: "Workshop Library" })).toBeVisible();
    check();
  });
}

test("Library policy Help opens the protected history section without saving a draft", async ({ page }) => {
  await signIn(page);
  const check = await onlyAppOrigin(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/settings?category=projects");
  await page.getByRole("button", { name: "Revision policies" }).click();
  const retention = page.getByRole("combobox", { name: "Retention" });
  await retention.selectOption("progressive");
  const question = page.getByRole("button", { name: "Help for Protected history" });
  await question.press("Enter");
  await expect(page.getByRole("tooltip")).toBeInViewport();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  const sheet = page.getByRole("dialog", { name: "Help" });
  await expect(sheet.getByRole("link", { name: "Open in Help" })).toHaveAttribute(
    "href",
    "/help/projects/project-configuration#protected-history",
  );
  await expect(sheet.locator("#protected-history")).toBeInViewport();
  await page.keyboard.press("Escape");
  await expect(question).toBeFocused();
  await expect(retention).toHaveValue("progressive");
  await page.reload();
  await page.getByRole("button", { name: "Revision policies" }).click();
  await expect(retention).toHaveValue("all");
  check();
});

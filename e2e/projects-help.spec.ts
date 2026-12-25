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

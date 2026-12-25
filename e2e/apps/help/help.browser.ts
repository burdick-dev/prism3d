import { expect, test } from "@playwright/test";
import { releaseManifest } from "../../release-document";

test("the published Help home opens without any other installed app or help pages", async ({ page }) => {
  await page.route("**/api/session/permissions", (route) => route.fulfill({ json: { role: "guest" } }));
  await page.goto("/help");
  expect((await releaseManifest(page)).apps.map(({ id }) => id)).toEqual(["help"]);
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { name: "Help", level: 1 })).toBeVisible();
  await expect(main.getByRole("status")).toBeVisible();
  await expect(main.getByRole("alert")).toHaveCount(0);
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(main.getByRole("status")).toBeInViewport({ ratio: 1 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});

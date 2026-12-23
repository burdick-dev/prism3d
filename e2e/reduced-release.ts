import { expect, test } from "@playwright/test";
import { releaseManifest } from "./release-document";
import { setUpWorkshop, setupCode } from "./sign-in";

test("the Workshop and Filament frames omit Projects when the deployment does not install it", async ({ page }) => {
  const projectRequests: string[] = [];
  page.on("request", (request) => {
    const { pathname } = new URL(request.url());
    if (pathname.startsWith("/api/projects/") || pathname.startsWith("/projects/assets/")) {
      projectRequests.push(pathname);
    }
  });
  await setUpWorkshop(page, setupCode());
  const nav = page.getByRole("navigation", { name: "Main" });
  await expect(nav.getByRole("link")).toHaveCount(2);
  expect((await releaseManifest(page)).apps.map(({ id }) => id)).toEqual(["printers", "filament", "settings"]);
  await nav.getByRole("link", { name: "Filament" }).click();
  await expect(page.getByRole("searchbox", { name: "Find a spool" })).toBeVisible();
  await expect(nav.getByRole("link")).toHaveCount(2);
  expect((await releaseManifest(page)).apps.map(({ id }) => id)).toEqual(["printers", "filament", "settings"]);
  expect(projectRequests).toEqual([]);
  expect((await page.request.get("/library")).status()).toBe(404);
});

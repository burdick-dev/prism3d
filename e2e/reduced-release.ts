import { expect, test } from "@playwright/test";
import { releaseManifest } from "./release-document";
import { setUpWorkshop, setupCode } from "./sign-in";

test("the reduced Workshop omits Production and keeps the destinations it installed", async ({ page }) => {
  const projects = process.env["PRISM3D_E2E_PROJECTS_INSTALLED"] === "true";
  const expectedApps = ["printers", "filament", ...(projects ? ["projects"] : []), "help", "settings"];
  const omittedRequests: string[] = [];
  page.on("request", (request) => {
    const { pathname } = new URL(request.url());
    if (
      pathname.startsWith("/api/production/") ||
      pathname.startsWith("/assets/apps/production/") ||
      (!projects && (pathname.startsWith("/api/projects/") || pathname.startsWith("/projects/assets/")))
    ) {
      omittedRequests.push(pathname);
    }
  });
  await setUpWorkshop(page, setupCode());
  const nav = page.getByRole("navigation", { name: "Main" });
  async function expectSelection() {
    await expect(nav.getByRole("link", { name: "Production", exact: true })).toHaveCount(0);
    expect((await releaseManifest(page)).apps.map(({ id }) => id)).toEqual(expectedApps);
    const map = await page.locator('script[type="importmap"]').textContent();
    expect(map).not.toContain("@prism3d/production/");
  }
  await expectSelection();
  await nav.getByRole("link", { name: "Filament" }).click();
  await expect(page.getByRole("searchbox", { name: "Find a spool" })).toBeVisible();
  await expectSelection();
  if (projects) {
    await nav.getByRole("link", { name: "Workspace" }).click();
    await expect(page.getByRole("link", { name: "My Designs" })).toBeVisible();
    await expectSelection();
  } else {
    await expect(nav.getByRole("link")).toHaveCount(2);
    await page.goto("/settings?category=projects");
    const categories = page.getByRole("navigation", { name: "Settings categories" });
    await expect(categories.getByRole("link", { name: "General" })).toHaveAttribute("aria-current", "page");
    await expect(categories.getByRole("link", { name: "Library" })).toHaveCount(0);
    expect((await page.request.get("/library")).status()).toBe(404);
  }
  expect(omittedRequests).toEqual([]);
  expect((await page.request.get("/production", { maxRedirects: 0 })).status()).toBe(404);
});

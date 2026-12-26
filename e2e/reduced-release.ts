import { expect, test } from "@playwright/test";
import { reducedSandbox } from "./composed-sandbox";
import { verifyWorkshopDatabases } from "./owner-database";
import { releaseManifest } from "./release-document";
import { setUpWorkshop, setupCode } from "./sign-in";

test("the reduced Workshop omits Production and keeps the destinations it installed", async ({
  page,
  baseURL,
}, info) => {
  const sandbox = reducedSandbox(info.project.name);
  expect(baseURL).toBe(sandbox.baseURL);
  const projects = sandbox.profile === "without-workflow";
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
  await setUpWorkshop(page, setupCode(sandbox.project));
  verifyWorkshopDatabases(sandbox.profile);
  const nav = page.getByRole("navigation", { name: "Main" });
  async function expectSelection() {
    await expect(nav.getByRole("link", { name: "Production", exact: true })).toHaveCount(0);
    expect((await releaseManifest(page)).apps.map(({ id }) => id)).toEqual(expectedApps);
    const map = JSON.parse((await page.locator('script[type="importmap"]').textContent()) ?? "{}");
    const omitted = projects ? ["production"] : ["production", "projects"];
    expect(Object.keys(map.imports).filter((key) => omitted.includes(key.split("/")[1] ?? ""))).toEqual([]);
  }
  await expectSelection();
  await page.getByRole("link", { name: "Help", exact: true }).click();
  const help = page.getByRole("main");
  await expect(help.getByRole("region")).toHaveCount(expectedApps.length);
  await expect(help.getByRole("list")).toHaveCount(expectedApps.length);
  await expect(help.getByRole("region", { name: "Production" })).toHaveCount(0);
  await expect(help.getByRole("region", { name: "Library" })).toHaveCount(projects ? 1 : 0);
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
    await categories.getByRole("link", { name: "Storage" }).click();
    await expect(page.getByRole("button", { name: "Check all" })).toBeEnabled();
    await expect(page.getByRole("button", { name: "New projects" })).toHaveCount(0);
    expect((await page.request.get("/library", { maxRedirects: 0 })).status()).toBe(404);
    expect((await page.request.get("/api/projects/health", { maxRedirects: 0 })).status()).toBe(404);
  }
  expect(omittedRequests).toEqual([]);
  expect((await page.request.get("/production", { maxRedirects: 0 })).status()).toBe(404);
  expect((await page.request.get("/api/production/queue", { maxRedirects: 0 })).status()).toBe(404);
});

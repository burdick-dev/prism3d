import { expect, type Page, test } from "@playwright/test";

async function configureProjectSession(page: Page) {
  await page.evaluate(async () => {
    const name = "@prism3d/shared/runtime";
    const { runtimeFor } = await import(name);
    runtimeFor(document).setSession({
      epoch: 0,
      access: { role: "member", profile: "fixture", version: 1, printer_ids: null },
    });
  });
}

test("the built Projects layout loads its own elements and API with only Projects installed", async ({ page }) => {
  const paths: string[] = [];
  page.on("request", (request) => paths.push(new URL(request.url()).pathname));
  await page.route("**/api/projects/library", (route) =>
    route.fulfill({
      json: { projects: [], storage_configured: true },
    }),
  );
  await page.goto("/");
  await configureProjectSession(page);
  expect(paths.filter((path) => path.startsWith("/api/"))).toEqual([]);
  await page.getByRole("button", { name: "Show projects-page", exact: true }).click();
  await expect(page.getByRole("heading", { name: "No saved projects yet" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Add to Library" })).toHaveAttribute("href", "/library/import");
  expect(paths).toContain("/elements/projects-library.css");
  expect(paths).toContain("/elements/projects-library.js");
  expect(paths.filter((path) => path.startsWith("/api/"))).toEqual(["/api/projects/library"]);
  await expect(page.locator("prism3d-frame,settings-page")).toHaveCount(0);
  expect(paths.filter((path) => /\/(printers|filament|production|settings)(?:[/-]|$)/.test(path))).toEqual([]);
});

test("the bare Projects layout opens Workspace without requesting release configuration", async ({ page }) => {
  const paths: string[] = [];
  page.on("request", (request) => paths.push(new URL(request.url()).pathname));
  await page.route("**/api/projects/designs", (route) =>
    route.fulfill({
      json: { items: [], revision: "one", scope: "fixture" },
    }),
  );
  await page.route("**/api/projects/library", (route) =>
    route.fulfill({
      json: { projects: [], storage_configured: true },
    }),
  );
  await page.goto("/workspace");
  await configureProjectSession(page);
  await page.getByRole("button", { name: "Show projects-page", exact: true }).click();
  await expect(page.getByRole("link", { name: "My Designs", exact: true })).toHaveAttribute("aria-current", "page");
  await expect(page.getByRole("heading", { name: "0 projects" })).toBeVisible();
  expect(paths.filter((path) => path.startsWith("/api/"))).toEqual(["/api/projects/designs", "/api/projects/library"]);
  await page.getByRole("link", { name: "Browse Library" }).click();
  await expect(page).toHaveURL("/library");
  await expect(page.getByRole("heading", { name: "No saved projects yet" })).toBeVisible();
  await page.goBack();
  await expect(page.getByRole("link", { name: "Browse Library" })).toBeFocused();
  await expect(page.locator("prism3d-frame,settings-page")).toHaveCount(0);
});

test("a bare placement uses its original asset directory after in-app history moves to a nested route", async ({
  page,
}) => {
  await page.route("**/api/projects/artifacts", (route) =>
    route.fulfill({
      json: { artifacts: [] },
      headers: { "X-Prism3D-Import-Scope": "fixture" },
    }),
  );
  await page.goto("/");
  await configureProjectSession(page);
  await page.evaluate(() => history.pushState(null, "", "/workspace/uploads"));
  const stylesheet = page.waitForResponse("**/elements/projects-print-uploads.css");
  await page.getByRole("button", { name: "Show projects-page", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Your print uploads" })).toBeVisible();
  expect(new URL((await stylesheet).url()).pathname).toBe("/elements/projects-print-uploads.css");
});

test("the bare host refuses both an unknown Projects element and another owner without requesting either", async ({
  page,
}) => {
  const paths: string[] = [];
  page.on("request", (request) => paths.push(new URL(request.url()).pathname));
  await page.goto("/");
  const rejections = await page.evaluate(async () => {
    const name = "@prism3d/shared/runtime";
    const { runtimeFor } = await import(name);
    const runtime = runtimeFor(document);
    const results = await Promise.allSettled([
      runtime.place("projects", "projects-missing"),
      runtime.place("settings", "settings-page"),
    ]);
    return results.map((result) => result.status === "rejected" && result.reason.message);
  });
  expect(rejections).toEqual(["No publication for projects-missing", "not-installed"]);
  expect(paths.filter((path) => path.startsWith("/elements/"))).toEqual([]);
});

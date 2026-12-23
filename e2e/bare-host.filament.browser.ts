import { expect, type Page, test } from "@playwright/test";
import type { runtimeFor } from "../shared/web/src/runtime";

const spoolAsset = "/elements/filament-spool";
const showSpool = (page: Page) => page.getByRole("button", { name: "Show filament-spool", exact: true });
const unassignedSpool = (page: Page) => page.getByRole("status", { name: "Spool not found" });

test("the real spool is lazy and its scoped stylesheet loads before the module", async ({ page }) => {
  const paths: string[] = [];
  page.on("request", (request) => paths.push(new URL(request.url()).pathname));
  const sheet = Promise.withResolvers<void>();
  await page.route(`**${spoolAsset}.css`, async (route) => {
    await sheet.promise;
    await route.continue();
  });
  await page.goto("/");
  expect(paths).not.toContain(`${spoolAsset}.css`);
  expect(paths).not.toContain(`${spoolAsset}.js`);
  expect(paths).not.toContain("/lit.js");

  try {
    const requested = page.waitForRequest(`**${spoolAsset}.css`);
    await showSpool(page).click();
    await requested;
    await expect(showSpool(page)).toBeDisabled();
    expect(paths).not.toContain(`${spoolAsset}.js`);
  } finally {
    sheet.resolve();
  }

  await expect(unassignedSpool(page)).toBeVisible();
  await expect(page.locator("filament-spool")).toHaveCSS("display", "block");
  expect(paths).toContain("/lit.js");
  expect(paths).toContain(`${spoolAsset}.js`);
});

test("two bare placements of the spool share its registration, stylesheet and runtime", async ({ page }) => {
  const runtimes: string[] = [];
  page.on("request", (request) => {
    const path = new URL(request.url()).pathname;
    if (path === "/runtime.js") runtimes.push(path);
  });
  await page.goto("/");
  await showSpool(page).click();
  await expect(unassignedSpool(page)).toHaveCount(1);
  await showSpool(page).click();
  await expect(unassignedSpool(page)).toHaveCount(2);
  await expect(page.locator(`link[rel="stylesheet"][href="${spoolAsset}.css"]`)).toHaveCount(1);
  expect(runtimes).toEqual(["/runtime.js"]);
});

for (const extension of ["css", "js"]) {
  test(`a missing spool ${extension} leaves the real inventory usable and reload restores the spool`, async ({
    page,
  }) => {
    await page.route(`**${spoolAsset}.${extension}`, (route) => route.abort(), { times: 1 });
    await page.goto("/");
    await showSpool(page).click();
    await expect(page.getByRole("alert")).toBeVisible();
    await expect(unassignedSpool(page)).toHaveCount(0);
    await expect(page.locator(`link[rel="stylesheet"][href="${spoolAsset}.css"]`)).toHaveCount(0);

    await page.evaluate(() => history.replaceState(null, "", "/unpublished"));
    await page.getByRole("button", { name: "Show filament-inventory" }).click();
    await expect(page.getByRole("link", { name: "Go to my spools" })).toHaveAttribute("href", "/filament/spools");
    await page.evaluate(() => history.replaceState(null, "", "/"));
    await page.reload();
    await showSpool(page).click();
    await expect(unassignedSpool(page)).toBeVisible();
    await expect(page.getByRole("alert")).toHaveCount(0);
  });
}

for (const mode of ["open", "closed"]) {
  test(`the bare host blocks a published element's ${mode} shadow root`, async ({ page }) => {
    // The shipped spool follows the rule, so only the negative case replaces the publication.
    await page.route(`**${spoolAsset}.js`, (route) =>
      route.fulfill({
        contentType: "text/javascript",
        body: `export class element extends HTMLElement {
          connectedCallback() {
            const result = document.createElement("output");
            try {
              HTMLElement.prototype.attachShadow.call(this, { mode: "${mode}" });
              result.dataset.outcome = "attached";
            } catch (error) {
              result.dataset.outcome = error.name;
            }
            this.append(result);
          }
        }`,
      }),
    );
    await page.goto("/");
    await showSpool(page).click();
    await expect(page.getByRole("status")).toHaveAttribute("data-outcome", "NotSupportedError");
  });
}

test("the built Filament layout navigates and places catalog without a release shell or Settings", async ({ page }) => {
  const api: string[] = [];
  await page.route("**/api/**", async (route) => {
    const { pathname } = new URL(route.request().url());
    api.push(pathname);
    switch (pathname) {
      case "/api/filament/catalog":
        return route.fulfill({
          json: {
            version: "fixture",
            attribution: null,
            filament_count: 1,
            brand_count: 1,
            materials: [],
            brands: [],
            colors: [],
          },
        });
      case "/api/filament/catalog/filaments":
        return route.fulfill({
          json: {
            total: 1,
            offset: 0,
            attribution: null,
            filaments: [
              {
                id: "fixture-pla",
                brand: "Example Filament",
                name: "Fixture PLA",
                material: "PLA",
                diameters: [1.75],
                color_count: 1,
                swatches: ["#809040"],
                nozzle: null,
                bed: null,
                drying: null,
                discontinued: false,
                owned: 0,
              },
            ],
          },
        });
      case "/api/filament/events":
        return route.fulfill({ contentType: "text/event-stream", body: ": open\n\n" });
      default:
        return route.fulfill({ status: 404 });
    }
  });
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Prism3D filament" })).toBeVisible();
  await page.evaluate(async () => {
    const specifier = "@prism3d/shared/runtime";
    const configured: { runtimeFor: typeof runtimeFor } = await import(specifier);
    configured.runtimeFor(document).setSession({ epoch: 1, access: { role: "guest" } });
    history.replaceState(null, "", "/filament/catalog");
  });
  await page.getByRole("button", { name: "Show filament-inventory" }).click();
  await expect(page.getByRole("searchbox", { name: "Search the catalog" })).toBeVisible();
  await expect(page.getByRole("link", { name: /Fixture PLA/ })).toHaveAttribute(
    "href",
    "/filament/catalog/fixture-pla",
  );
  await expect(page.locator('link[rel="stylesheet"][href="/elements/filament-catalog.css"]')).toHaveCount(1);
  await expect(page.locator("prism3d-frame, settings-page, printers-card")).toHaveCount(0);
  expect(new Set(api)).toEqual(
    new Set(["/api/filament/catalog", "/api/filament/catalog/filaments", "/api/filament/events"]),
  );
});

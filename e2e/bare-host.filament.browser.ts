import { expect, test } from "@playwright/test";
import type { runtimeFor } from "../shared/web/src/runtime";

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

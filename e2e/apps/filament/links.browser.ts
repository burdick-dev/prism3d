import { expect, test } from "@playwright/test";
import { overview, page as results } from "../../../apps/filament/web/src/catalog/__tests__/fixtures";
import { emptyStock, fixture, json } from "./api";

const source = "https://catalog.example/filaments/a-long-source-address-that-must-wrap-on-a-phone";

for (const [width, colorScheme, accent, ink] of [
  [1280, "dark", "rgb(230, 233, 238)", "rgb(236, 238, 241)"],
  [390, "light", "rgb(46, 52, 64)", "rgb(35, 38, 45)"],
] as const) {
  test(`empty inventory distinguishes the catalog chip from its external credit in ${colorScheme}`, async ({
    context,
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.emulateMedia({ colorScheme });
    await fixture(context, {
      "GET /api/filament/spools": json({ ...emptyStock, attribution: `Catalog data (${source}).` }),
      "GET /api/filament/catalog": json(overview),
      "GET /api/filament/catalog/filaments": json(results([])),
    });
    await page.goto("/filament/spools?printers=api");
    const catalog = page.getByRole("link", { name: "Find a filament in the catalog to add one" });
    const credit = page.getByRole("link", { name: source });
    await expect(catalog).toHaveAttribute("href", "/filament/catalog");
    await expect(catalog).toHaveCSS("text-decoration-line", "none");
    await expect(catalog).toHaveCSS("border-radius", "999px");
    await expect(credit).toHaveAttribute("href", source);
    await expect(credit).toHaveAttribute("target", "_blank");
    await expect(credit).toHaveAttribute("rel", "noreferrer");
    await expect(credit).toHaveCSS("text-decoration-line", "underline");
    await expect(credit).toHaveCSS("color", accent);
    await expect(credit).toHaveText(`${source} ↗`);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);

    await credit.hover();
    await expect(credit).toHaveCSS("color", ink);
    await page.mouse.move(0, 0);
    await page.keyboard.press("Shift");
    await credit.focus();
    await expect(credit).toHaveCSS("outline-color", accent);
    await expect(credit).toHaveCSS("outline-width", "2px");
    await expect(credit).toHaveCSS("color", ink);
    await context.route(source, (route) => route.fulfill({ contentType: "text/html", body: "<p>Catalog</p>" }));
    const opened = page.waitForEvent("popup");
    await page.keyboard.press("Enter");
    const external = await opened;
    await expect(external).toHaveURL(source);
    await external.close();
    await page.keyboard.press("Shift+Tab");
    await expect(catalog).toBeFocused();
    await expect(catalog).toHaveCSS("outline-color", accent);
    await expect(catalog).toHaveCSS("outline-width", "2px");
    await expect(catalog).toHaveCSS("outline-offset", "2px");
    await page.keyboard.press("Enter");
    await expect(page).toHaveURL("/filament/catalog");
    await expect(page.getByRole("searchbox", { name: "Search the catalog" })).toBeVisible();
  });
}

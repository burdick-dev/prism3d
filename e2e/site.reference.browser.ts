import { expect, test } from "@playwright/test";

for (const width of [1440, 390, 320]) {
  test(`at ${width}px Docs opens the first guide without an intermediate document`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/docs/filament/labels/");
    const home = "/docs/help/workshop/";
    const header = page.getByRole("banner");
    if (width !== 1440) await header.getByRole("button", { name: "Menu" }).press("Enter");
    const nav = width === 1440 ? header : page.getByRole("dialog");
    const docs = nav.getByRole("link", { name: "Docs", exact: true });
    await expect(docs).toHaveAttribute("aria-current", "location");
    const documents: string[] = [];
    page.on("request", (request) => {
      if (request.isNavigationRequest()) documents.push(new URL(request.url()).pathname);
    });
    await docs.press("Enter");
    await expect(page).toHaveURL(home);
    await expect(page.getByRole("article")).toBeVisible();
    expect(documents).toEqual([home]);
    await expect(header.getByRole("link", { name: "Docs", exact: true, includeHidden: true })).toHaveAttribute(
      "aria-current",
      "page",
    );
    await expect(page.getByRole("contentinfo").getByRole("link", { name: "Getting started" })).toHaveAttribute(
      "href",
      home,
    );
    if (width === 1440)
      await expect(page.getByRole("main").getByRole("link", { name: "Docs", exact: true })).toHaveAttribute(
        "href",
        home,
      );
  });

  test(`at ${width}px local search connects troubleshooting, printer support and public notes`, async ({
    page,
    baseURL,
  }) => {
    const origins = new Set<string>();
    page.on("request", (request) => origins.add(new URL(request.url()).origin));
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/docs/");
    await expect(page).toHaveURL("/docs/help/workshop/");
    const menu = page.locator(".phone-sections > summary");
    if (width !== 1440) await menu.press("Enter");
    const query = page.getByRole("searchbox");
    await query.fill("refused");
    await query.press("Enter");
    const main = page.getByRole("main");
    const troubleshooting = "/docs/help/troubleshooting/";
    const notes = "/docs/release-notes/";
    await main.locator(`a[href="${troubleshooting}#moonraker-refused-the-api-key"]`).press("Enter");
    const article = page.getByRole("article");
    await expect(article.locator("a[data-external]")).toHaveAttribute(
      "href",
      "https://github.com/burdick-dev/prism3d/issues/new/choose",
    );
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    await article.locator('a[data-help="printers.supported"]').press("Enter");
    await expect(page).toHaveURL("/docs/printers/supported/");
    await expect(article.getByRole("table")).toBeVisible();
    await page.goBack();
    await article.locator('a[data-site="docs/release-notes"]').press("Enter");
    await expect(page).toHaveURL(notes);
    await expect(article.locator("pre, a[href^='https:']")).toHaveCount(0);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    if (width !== 1440) await menu.press("Enter");
    const nav = page.getByRole("navigation", { name: "Documentation" });
    await expect(nav.locator("[aria-current]")).toHaveAttribute("href", notes);
    await query.fill("release notes");
    await query.press("Enter");
    await main.locator(`a[href="${notes}"]`).press("Enter");
    await article.locator(`a[href="${troubleshooting}"]`).press("Enter");
    await expect(page).toHaveURL(troubleshooting);
    expect([...origins]).toEqual([baseURL]);
  });
}

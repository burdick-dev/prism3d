import { expect, test } from "@playwright/test";

for (const width of [1440, 390, 320]) {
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
    await expect(article.getByRole("note")).toBeVisible();
    await expect(article.locator("time, pre, a[href^='https:']")).toHaveCount(0);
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

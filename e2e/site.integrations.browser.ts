import { expect, test } from "@playwright/test";

for (const width of [1440, 390]) {
  test(`at ${width}px an OctoPrint search reaches Spoolman setup and the spool list guide`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/docs/search/?q=OctoPrint");
    const match = page.getByRole("main").locator('a[href="/docs/filament/spoolman-clients/#octoprint"]');
    await expect(match).toBeVisible();
    await match.click();
    await expect(page.locator("h2:target")).toHaveId("octoprint");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    await page.getByRole("article").locator('a[href="/docs/filament/find-spool/"]').click();
    await expect(page).toHaveURL("/docs/filament/find-spool/");
  });
}

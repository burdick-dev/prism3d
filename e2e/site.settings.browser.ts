import { expect, test } from "@playwright/test";

for (const width of [1440, 390]) {
  test(`at ${width}px Filament Help distinguishes client credentials from Spoolman access`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/docs/search/?q=revoke");
    await page.getByRole("main").locator('a[href^="/docs/filament/api-clients/"]').first().press("Enter");
    const article = page.getByRole("article");
    await article.locator('a[href="/docs/filament/spoolman-access/"]').press("Enter");
    await expect(page).toHaveURL("/docs/filament/spoolman-access/");
    await article.locator('a[href="/docs/filament/api-clients/"]').press("Enter");
    await expect(article.getByRole("table")).toBeVisible();
    expect(await page.evaluate(() => document.body.scrollWidth)).toBe(width);
  });

  test(`at ${width}px Tailscale links back to the Network card's proxy and device guidance`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/docs/settings/network/");
    const article = page.getByRole("article");
    await article.locator('a[href="/docs/help/tailscale/"]').press("Enter");
    await expect(article.locator('a[href="/docs/settings/network/#trusted-proxies"]')).toBeVisible();
    await article.locator('a[href="/docs/settings/network/#tailscale"]').press("Enter");
    await expect(page.locator("h2:target")).toHaveId("tailscale");
  });
}

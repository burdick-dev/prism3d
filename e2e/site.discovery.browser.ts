import { expect, test } from "@playwright/test";

for (const width of [1440, 320]) {
  test(`search at ${width}px starts in the reader's area and keeps the query across scopes`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    const query = page.getByRole("searchbox");
    const scopes = page.getByRole("navigation", { name: "Search scope" });
    const guides = page.locator('.results a[href^="/docs/"]');
    const operations = page.locator('.results a[href^="/developers/"]');
    for (const path of ["/docs/help/workshop/", "/developers/guides/"]) {
      await page.goto(path);
      if (width === 320) await page.locator(".phone-sections > summary").press("Enter");
      await query.fill("add a spool");
      await query.press("Enter");
      await expect(scopes).toBeVisible();
      await expect(query).toHaveValue("add a spool");
      if (path.startsWith("/docs/")) {
        await expect(guides.first()).toHaveAttribute("href", "/docs/filament/add-spool/");
        await expect(operations).toHaveCount(0);
      } else {
        await expect(operations.first()).toBeVisible();
        await expect(guides).toHaveCount(0);
      }
    }
    await scopes.getByRole("link", { name: "All" }).press("Enter");
    await expect(guides.first()).toBeVisible();
    await expect(operations.first()).toBeVisible();
    await scopes.getByRole("link", { name: "User docs" }).click();
    await expect(guides.first()).toBeVisible();
    await expect(operations).toHaveCount(0);
    await query.fill("weigh a spool");
    await query.press("Enter");
    await expect(guides.first()).toHaveAttribute("href", "/docs/filament/weight/");
    await expect(operations).toHaveCount(0);
    await scopes.getByRole("link", { name: "Developers" }).click();
    await expect(operations.first()).toBeVisible();
    await expect(query).toHaveValue("weigh a spool");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
  });

  test(`at ${width}px the missing-page search leads into the workshop walkthrough`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/404.html");
    const main = page.getByRole("main");
    await expect(main.locator('a[href="/docs/help/workshop/"]')).toBeVisible();
    await expect(main.locator('a[href="/developers/"]')).toBeVisible();
    const query = main.getByRole("searchbox");
    await query.fill("your first workshop");
    await query.press("Enter");
    await main.locator('.results a[href^="/docs/first-workshop/"]').click();
    const guide = page.getByRole("article");
    await expect(guide.locator('a[href="/docs/install/"]')).toBeVisible();
    await guide.locator('a[href="/docs/printers/connect/"]').click();
    await expect(page.locator('article a[href="/docs/printers/monitor/"]')).toBeVisible();
    await page
      .getByRole("region", { name: "Related tasks" })
      .locator('a[href="/docs/printers/print-history/"]')
      .click();
    await expect(page).toHaveURL("/docs/printers/print-history/");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
  });
}

test("an empty scoped search can broaden to a developer parameter without losing the query", async ({ page }) => {
  await page.goto("/docs/search/?q=allow_archived&scope=docs");
  await expect(page.locator(".results > p")).toBeVisible();
  await expect(page.locator(".results a")).toHaveCount(0);
  await page.getByRole("navigation", { name: "Search scope" }).getByRole("link", { name: "All" }).click();
  await expect(page.getByRole("searchbox")).toHaveValue("allow_archived");
  await page.locator('.results a[href="/developers/api/spoolman/findSpools/#parameters"]').click();
  await expect(page.getByRole("cell", { name: "allow_archived", exact: true })).toBeVisible();
});

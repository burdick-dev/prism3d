import { expect, type Page, test } from "@playwright/test";

async function navigation(page: Page) {
  const disclosure = page.locator(".phone-sections > summary");
  if (await disclosure.isVisible()) await disclosure.press("Enter");
  return page.getByRole("navigation", { name: "Documentation" });
}

for (const width of [1440, 390, 320]) {
  test(`at ${width}px the developer cards lead to keyboard-accessible APIs and schemas`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/developers/");
    const cards = page.getByRole("navigation", { name: "Developers" }).getByRole("link");
    await expect(cards).toHaveCount(4);
    await page.evaluate(() => document.fonts.ready);
    expect(await cards.evaluateAll((links) => new Set(links.map((a) => a.getBoundingClientRect().x)).size)).toBe(
      width === 1440 ? 4 : 1,
    );
    await page.screenshot({ path: info.outputPath("developers.png") });
    await cards.filter({ has: page.getByRole("heading", { name: "API reference" }) }).press("Enter");
    // Wait for the reference stylesheet before measuring the two columns.
    await page.waitForURL("/developers/api/filament/getToken/");
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    const examples = page.getByRole("complementary", { name: "Examples" });
    const request = examples.locator("pre").first();
    await expect(request).toBeVisible();
    const left = await page.getByRole("main").boundingBox();
    const right = await request.boundingBox();
    if (!left || !right) throw new Error("Missing endpoint or request panel");
    if (width === 1440) expect(right.x).toBeGreaterThanOrEqual(left.x + left.width);
    else expect(right.y).toBeGreaterThanOrEqual(left.y + left.height);
    await page.screenshot({ path: info.outputPath("token.png") });
    const schema = page.getByRole("main").locator("details").first();
    await schema.locator("summary").press("Enter");
    await expect(schema.locator("pre")).toBeVisible();
    expect(JSON.parse((await schema.locator("pre").textContent()) ?? "null").required).toEqual([
      "grant_type",
      "client_id",
      "client_secret",
    ]);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    const nav = await navigation(page);
    const token = nav.locator('a[href="/developers/api/filament/getToken/"]');
    const spools = nav.locator('a[href="/developers/api/spoolman/findSpools/"]');
    await expect(token).toBeVisible();
    await expect(spools).toBeHidden();
    await nav.locator("summary").filter({ hasText: "Spoolman-compatible API · Spool" }).press("Enter");
    await expect(token).toBeVisible();
    await spools.press("Enter");
    await expect(page.getByRole("table", { name: "Parameters" })).toBeVisible();
    await expect(page.getByRole("table", { name: "Responses" })).toBeVisible();
    if (width === 1440) {
      await expect(token).toBeHidden();
      await expect(nav.locator("[aria-current]")).toBeInViewport({ ratio: 1 });
      await expect(nav.getByRole("searchbox")).toBeInViewport({ ratio: 1 });
    }
    await page.screenshot({ path: info.outputPath("spoolman.png") });
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
  });
}

for (const width of [1440, 320]) {
  test(`at ${width}px a developer can trace the catalog to its API and find it again by search`, async ({
    page,
  }, info) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/developers/");
    const main = page.getByRole("main");
    const catalog = "/developers/architecture/filament-catalog/";
    await main.locator('a[href="/developers/architecture/"]').press("Enter");
    // Enter can commit navigation before the stylesheet that wraps the request example loads.
    await page.waitForURL("/developers/architecture/");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    await main.locator(`a[href="${catalog}"]`).press("Enter");
    await expect(page).toHaveURL(catalog);
    await expect(main.getByRole("figure")).toBeVisible();
    await page.screenshot({ path: info.outputPath("filament-catalog.png") });
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    await main.locator('a[href="/developers/api/filament/searchCatalog/"]').press("Enter");
    await expect(page.getByRole("table", { name: "Parameters" })).toBeVisible();
    const query = (await navigation(page)).getByRole("searchbox");
    await query.fill("errata");
    await query.press("Enter");
    await main.locator(`a[href="${catalog}#sources"]`).press("Enter");
    await expect(main.locator("h2:target")).toHaveId("sources");
  });
}

for (const width of [1440, 390]) {
  test(`at ${width}px Guides and Architecture can open independently`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/developers/guides/inventory/");
    const nav = await navigation(page);
    const guide = nav.locator('a[href="/developers/guides/inventory/"]');
    const catalog = nav.locator('a[href="/developers/architecture/filament-catalog/"]');
    await expect(guide).toHaveAttribute("aria-current", "page");
    await expect(guide).toBeVisible();
    await expect(catalog).toBeHidden();
    await nav.getByText("Architecture", { exact: true }).press("Space");
    await expect(catalog).toBeVisible();
    await expect(guide).toBeVisible();
    await nav.getByText("Guides", { exact: true }).click();
    await expect(guide).toBeHidden();
    await expect(nav.getByRole("searchbox")).toBeVisible();
    await catalog.press("Enter");
    await page.waitForURL("/developers/architecture/filament-catalog/");
    const current = (await navigation(page)).locator("[aria-current]");
    await expect(current).toHaveAttribute("href", "/developers/architecture/filament-catalog/");
    await expect(current).toBeVisible();
  });

  test(`at ${width}px a guide links to its operation and local search finds the quickstart`, async ({
    page,
    baseURL,
  }) => {
    const origins = new Set<string>();
    page.on("request", (request) => origins.add(new URL(request.url()).origin));
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/developers/");
    const main = page.getByRole("main");
    await main.getByRole("link", { name: "Integration guides" }).press("Enter");
    await main.getByRole("link", { name: "read inventory" }).press("Enter");
    await main.getByRole("link", { name: "List spools" }).press("Enter");
    await expect(page).toHaveURL("/developers/api/filament/listSpools/");
    const query = (await navigation(page)).getByRole("searchbox");
    await query.fill("docker compose");
    await query.press("Enter");
    await main.locator('a[href^="/developers/contribute/"]').press("Enter");
    await expect(main.locator("pre").first()).toBeVisible();
    await expect(main.getByRole("article").getByRole("link")).toHaveAttribute(
      "href",
      "https://github.com/burdick-dev/prism3d",
    );
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    expect([...origins]).toEqual([baseURL]);
    await page.goto("/developers/");
    await main.getByRole("link", { name: "How to contribute" }).press("Enter");
    await expect(page).toHaveURL("/developers/contribute/");
  });
}

test("local search opens the matching operation without expanding a hidden schema", async ({ page }) => {
  await page.goto("/docs/search/?q=allow_archived");
  const match = page.getByRole("main").locator('a[href^="/developers/api/spoolman/findSpools/"]');
  await match.press("Enter");
  await expect(page.getByRole("cell", { name: "allow_archived", exact: true })).toBeVisible();
});

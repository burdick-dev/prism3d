import { expect, test } from "@playwright/test";

test("the desktop header remembers overrides, follows System live and marks the current area", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "dark" });
  await page.goto("/");
  const root = page.locator("html");
  const header = page.getByRole("banner");
  await page.setViewportSize({ width: 1060, height: 900 });
  await page.evaluate(() => document.fonts.ready);
  const system = header.getByRole("button", { name: "System" });
  expect(
    await system.evaluate((button) => {
      const label = document.createRange();
      label.selectNodeContents(button);
      return label.getClientRects().length;
    }),
  ).toBe(1);
  await expect(header.locator("[aria-current]")).toHaveAttribute("href", "/");
  await expect(header.getByRole("link", { name: "GitHub" })).toHaveAttribute(
    "href",
    "https://github.com/burdick-dev/prism3d",
  );
  await expect(header.getByRole("button", { name: "System" })).toHaveAttribute("aria-pressed", "true");
  await expect(root).toHaveAttribute("data-color-scheme", "dark");
  await header.getByRole("button", { name: "Light" }).click();
  await header.getByRole("link", { name: "Developers" }).click();
  await expect(header.locator("[aria-current]")).toHaveAttribute("href", "/developers/");
  await expect(root).toHaveAttribute("data-color-scheme", "light");
  await header.getByRole("button", { name: "System" }).click();
  await expect(root).toHaveAttribute("data-color-scheme", "dark");
  await page.emulateMedia({ colorScheme: "light" });
  await expect(root).toHaveAttribute("data-color-scheme", "light");
});

test("the phone menu contains focus, keeps theme changes open and restores focus after dismissal", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/docs/help/workshop/");
  const trigger = page.getByRole("button", { name: "Menu" });
  await trigger.press("Enter");
  const menu = page.getByRole("dialog");
  await expect(menu.getByRole("link", { name: "Product" })).toBeFocused();
  await expect(menu.locator("[aria-current]")).toHaveAttribute("href", "/docs/");
  await menu.getByRole("button", { name: "Dark" }).click();
  await expect(menu).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("data-color-scheme", "dark");
  await page.keyboard.press("Escape");
  await expect(trigger).toBeFocused();
  await trigger.click();
  await menu.getByRole("link", { name: "Developers" }).click();
  await expect(page).toHaveURL("/developers/");
  await expect(menu).toBeHidden();
});

for (const width of [1440, 390]) {
  test(`at ${width}px keyboard search opens the matching section without a remote service`, async ({
    page,
    baseURL,
  }) => {
    const origins = new Set<string>();
    page.on("request", (request) => origins.add(new URL(request.url()).origin));
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/docs/help/workshop/");
    if (width === 390) {
      await expect(page.getByRole("searchbox")).toBeHidden();
      await page.locator("summary").press("Enter");
    }
    await expect(page.getByRole("navigation", { name: "Documentation" })).toBeVisible();
    const query = page.getByRole("searchbox");
    await query.fill("offline");
    await query.press("Enter");
    await expect(query).toHaveValue("offline");
    const links = page.getByRole("main").getByRole("link");
    const match = links.and(page.locator('[href="/docs/printers/fleet/#check-an-offline-printer"]'));
    await expect(match).toBeVisible();
    await expect(match.locator("h2")).not.toBeEmpty();
    await expect(match.locator("small")).not.toBeEmpty();
    await match.press("Enter");
    await expect(page.locator("h2:target")).toHaveId("check-an-offline-printer");
    expect([...origins]).toEqual([baseURL]);
    expect(await page.evaluate(() => document.body.scrollWidth)).toBe(width);
  });
}

test("a failed local index load can recover to no matches, then find developer pages", async ({ page }) => {
  await page.route("**/pagefind/pagefind.js", (route) => route.abort(), { times: 1 });
  await page.goto("/docs/search/?q=developers");
  await expect(page.getByRole("alert")).toBeVisible();
  const query = page.getByRole("searchbox");
  await query.fill("zxqbvqqx");
  await query.press("Enter");
  await expect(page.locator(".results > p")).toBeVisible();
  await expect(page.locator(".results a")).toHaveCount(0);
  await query.fill("developers");
  await query.press("Enter");
  await expect(page.locator(".results a")).toHaveAttribute("href", "/developers/");
});

test("all three phone Install tabs open distinct pages without offering unreleased commands", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/docs/install/");
  const tabs = page.getByRole("navigation", { name: "Install product" });
  for (const path of ["/docs/install/filament/", "/docs/install/projects/", "/docs/install/"]) {
    await tabs.locator(`a[href="${path}"]`).press("Enter");
    await expect(page).toHaveURL(path);
    await expect(tabs.locator("[aria-current]")).toHaveAttribute("href", path);
    await expect(page.locator("article pre, article a[href*='github.com']")).toHaveCount(0);
    expect(await page.evaluate(() => document.body.scrollWidth)).toBe(390);
  }
});

test("Install keeps narrow product labels intact and scrolls only the tab row", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 740 });
  await page.goto("/docs/install/");
  const tabs = page.getByRole("navigation", { name: "Install product" });
  await page.evaluate(() => document.fonts.ready);
  expect(await tabs.evaluate((row) => row.scrollWidth > row.clientWidth)).toBe(true);
  const projects = tabs.getByRole("link", { name: "Projects by Prism3D" });
  await projects.focus();
  await expect(projects).toBeInViewport({ ratio: 1 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(320);
});

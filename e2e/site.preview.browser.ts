import { expect, test } from "@playwright/test";

const preview = process.env["CF_PAGES"] === "1";
const released = process.env["PRISM3D_SITE_RELEASED"] === "true";
const version = preview ? process.env["CF_PAGES_COMMIT_SHA"]?.slice(0, 7) : process.env["PRISM3D_SITE_VERSION"];

for (const width of [1440, 390, 320]) {
  test(`at ${width}px the build identity stays separate from the public release`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 844 });
    for (const path of ["/", "/docs/help/workshop/", "/developers/api/filament/listSpools/"]) {
      await page.goto(path);
      const banner = page.getByRole("complementary", { name: "Development preview" });
      const footer = page.getByRole("contentinfo");
      if (!preview) await expect(banner).toHaveCount(0);
      if (!version) {
        await expect(footer.locator("code, time")).toHaveCount(0);
        continue;
      }
      await expect(footer.locator("code")).toHaveText(version);
      await expect(footer.locator("time")).toBeVisible();
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
      if (!preview) continue;
      await expect(banner).toBeVisible();
      const link = banner.getByRole("link");
      if (released) await expect(link).toHaveAttribute("href", "https://prism3d.app/");
      else await expect(link).toHaveCount(0);
      for (const colorScheme of ["light", "dark"] as const) {
        await page.emulateMedia({ colorScheme });
        await expect(page.locator("html")).toHaveAttribute("data-color-scheme", colorScheme);
        await page.evaluate(() => document.fonts.ready);
        await expect(banner).toBeInViewport({ ratio: 1 });
        expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
        if (path === "/") await page.screenshot({ path: info.outputPath(`${colorScheme}.png`) });
      }
    }
  });
}

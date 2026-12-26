import { expect, test } from "@playwright/test";

for (const guide of ["/developers/guides/", "/developers/guides/inventory/"]) {
  test(`${guide} copies each server example by keyboard`, async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 844 });
    await page.addInitScript(() => {
      let text = "";
      Object.defineProperty(navigator, "clipboard", {
        value: {
          async writeText(value: string) {
            text = value;
          },
          async readText() {
            return text;
          },
        },
      });
    });
    await page.goto(guide);
    const examples = page.locator("article details");
    await expect(examples.getByRole("figure")).toHaveCount(1);
    for (const language of ["cURL", "Python", "JavaScript"]) {
      const block = examples.filter({ has: page.locator(`summary#${language}`) });
      if (language !== "cURL") await block.locator("summary").press("Enter");
      const button = block.getByRole("button", { name: `Copy ${language}` });
      const displayed = await block.locator("code").textContent();
      await button.press("Enter");
      await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe(displayed);
    }
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(320);
  });
}

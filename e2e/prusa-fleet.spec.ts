import { expect, test } from "@playwright/test";
import { signIn } from "./sign-in";

const base = "/api/printers/prusa-connect";
const target = {
  id: "5d21484d-2daf-45fb-a88b-b72f343bcd00",
  account_id: "08f850bd-74c3-468e-a955-d3b142100099",
  revision: "939e6577-9692-4189-a2bf-faad004badb8",
};

for (const width of [390, 1356]) {
  test(`personal Prusa snapshot refresh and removal at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    let removed = false;
    let state = "IDLE";
    await page.route(`**${base}`, (route) => {
      const printer = {
        ...target,
        connection: "Studio account",
        name: "Personal XL",
        location: "Office",
        model: "XL",
        online: true,
        state,
        checked_at: "2026-12-20T12:00:00Z",
      };
      return route.fulfill({ json: { printers: removed ? [] : [printer] } });
    });
    await page.route(`**${base}/*`, (route) => {
      const request = route.request();
      expect(request.method()).toBe("POST");
      expect(request.postDataJSON()).toEqual(target);
      if (request.url().endsWith("/refresh")) state = "PRINTING";
      else {
        expect(request.url()).toMatch(/\/remove$/);
        removed = true;
      }
      return route.fulfill({ status: 204 });
    });
    await signIn(page);
    const section = page.getByRole("region", { name: "Your Prusa Connect printers" });
    const card = section.getByRole("article", { name: "Personal XL" });
    await expect(card).toContainText(/idle/i);
    await expect(page.getByRole("heading", { name: "No printers yet" })).toHaveCount(0);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await card.getByRole("button", { name: "Refresh" }).click();
    await expect(card).toContainText(/printing/i);
    await card.getByRole("button", { name: "Remove" }).click();
    expect(removed).toBe(false);
    const dialog = page.getByRole("alertdialog", { name: "Remove Personal XL?" });
    await dialog.getByRole("button", { name: "Remove printer" }).click();
    await expect(card).toHaveCount(0);
    expect(removed).toBe(true);
  });
}

import { expect, type Locator, test } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  await page.route("**/api/session/permissions", (route) => route.fulfill({ json: { role: "guest" } }));
});

async function expectFocus(link: Locator, accent: string) {
  await expect(link).toBeFocused();
  await expect(link).toHaveCSS("outline-style", "solid");
  await expect(link).toHaveCSS("outline-width", "2px");
  await expect(link).toHaveCSS("outline-offset", "2px");
  await expect(link).toHaveCSS("outline-color", accent);
}

for (const colorScheme of ["light", "dark"] as const) {
  const accent = colorScheme === "light" ? "rgb(46, 52, 64)" : "rgb(230, 233, 238)";
  const ink = colorScheme === "light" ? "rgb(35, 38, 45)" : "rgb(236, 238, 241)";
  for (const width of [1356, 390]) {
    test(`Help distinguishes article jumps from external links in ${colorScheme} at ${width}px`, async ({ page }) => {
      await page.setViewportSize({ width, height: 844 });
      await page.emulateMedia({ colorScheme });
      const address = `https://example.test/${"a".repeat(80)}`;
      const label = "Review the restored workshop, check the backup and verify access before reopening";
      await page.route("**/help/help.workshop/index.html", (route) =>
        route.fulfill({
          contentType: "text/html",
          body: `<p><a data-help="help.upgrades">Restart</a> or
            <a data-help="help.backups" data-section="check-before-reopening">${label}</a>.</p>
            <p><a data-external href="${address}">${address}</a></p>`,
        }),
      );
      await page.goto("/help/help/workshop");
      const article = page.getByRole("article");
      const group = article.getByRole("group");
      const restart = group.getByRole("link", { name: "Restart" });
      const jump = group.getByRole("link", { name: label });
      const exit = article.getByRole("link", { name: address, exact: true });
      await expect(group).toHaveCSS("flex-wrap", "wrap");
      await expect(jump).toHaveAttribute("href", "/help/help/backups#check-before-reopening");
      await expect(jump).toHaveCSS("text-decoration-line", "none");
      await expect(jump).toHaveCSS("border-radius", "999px");
      await expect(exit).toHaveText(`${address} ↗`, { useInnerText: true });
      await expect(exit).toHaveCSS("text-decoration-line", "underline");
      await expect(exit).toHaveCSS("color", accent);
      if (width === 390) {
        expect(await jump.evaluate((node) => node.clientHeight)).toBeGreaterThan(
          await restart.evaluate((node) => node.clientHeight),
        );
      }
      expect(await article.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);

      await restart.press("Tab");
      await expectFocus(jump, accent);
      await page.keyboard.press("Tab");
      await expectFocus(exit, accent);
      await expect(exit).toHaveCSS("color", ink);
      await page.keyboard.press("Shift+Tab");
      await expectFocus(jump, accent);
      await page.keyboard.press("Enter");
      await expect(page).toHaveURL("/help/help/backups#check-before-reopening");
      await expect(article.getByRole("heading", { name: "Check before reopening" })).toBeInViewport();
    });
  }
}

test("Help opens an uninstalled article's public section in a separate tab", async ({ page, context }) => {
  await context.route("https://**", (route) => route.fulfill({ contentType: "text/html", body: "" }));
  await page.goto("/help/help/troubleshooting");
  const exit = page.getByRole("article").getByRole("link", { name: "a saved project is missing", exact: true });
  const address = "https://prism3d.app/docs/projects/find-project/#if-a-project-is-missing";
  await expect(exit).toHaveAttribute("href", address);
  await expect(exit).toHaveAttribute("rel", "noopener noreferrer");
  await expect(exit).toHaveAttribute("target", "_blank");
  await expect(exit).toHaveCSS("text-decoration-line", "underline");
  const opened = page.waitForEvent("popup");
  await exit.press("Enter");
  const popup = await opened;
  await expect(popup).toHaveURL(address);
  await expect(page).toHaveURL("/help/help/troubleshooting");
  await popup.close();
});

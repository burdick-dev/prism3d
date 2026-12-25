import { expect, test } from "@playwright/test";
import { onlyAppOrigin } from "./help-network";
import { signIn } from "./sign-in";

for (const width of [1356, 390]) {
  test(`at ${width}px Workshop recovers a failed Help group and distinguishes installed and public references`, async ({
    page,
  }) => {
    await signIn(page);
    const check = await onlyAppOrigin(page);
    await page.setViewportSize({ width, height: 844 });
    await page.route("**/help/help/index.json", (route) => route.fulfill({ status: 503 }), { times: 1 });
    await page.goto("/help");
    const general = page.getByRole("region", { name: "General" });
    await expect(general.getByRole("alert")).toBeVisible();
    await expect(page.getByRole("region", { name: "Printers" }).getByRole("listitem").first()).toBeVisible();
    await general.getByRole("button", { name: "Try again" }).click();
    const path = "/help/help/troubleshooting";
    await expect(general.locator(`a[href="${path}"]`)).toBeVisible();
    await page.getByRole("searchbox").fill("refused the API key");
    await page.locator(`.help-page-results a[href="${path}"]`).press("Enter");
    const article = page.getByRole("article");
    for (const href of [
      "https://prism3d.app/docs/release-notes/",
      "https://github.com/burdick-dev/prism3d/issues/new/choose",
    ]) {
      const exit = article.locator(`a[href="${href}"]`);
      await expect(exit).toHaveAttribute("target", "_blank");
      await expect(exit).toHaveAttribute("rel", "noopener noreferrer");
      await expect(article.locator(`a[href="${href}"] + small`)).toBeVisible();
    }
    await article.locator('a[href="/help/printers/supported"]').press("Enter");
    await expect(article.getByRole("table")).toBeVisible();
    check();
  });
}

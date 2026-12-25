import { expect, test } from "@playwright/test";
import { expectProductionPlaceholder } from "./production-placeholder";
import { publishedUrl } from "./release-document";

test("the reusable bare host mounts only the real Production publication", async ({ page }) => {
  const requests: string[] = [];
  page.on("request", (request) => requests.push(new URL(request.url()).pathname));
  await page.goto("/");
  const module = await publishedUrl(page, "@prism3d/production/page");
  expect(requests).not.toContain(new URL(module, page.url()).pathname);
  await expect(page.getByRole("button")).toHaveCount(1);
  await page.getByRole("button", { name: "Show production-page" }).click();
  await expectProductionPlaceholder(page);
  await expect(page.getByRole("navigation")).toHaveCount(0);
  expect(requests).toContain(new URL(module, page.url()).pathname);
  expect(requests.filter((path) => path.startsWith("/api/") || /\/elements\/(?!production-)/.test(path))).toEqual([]);
});

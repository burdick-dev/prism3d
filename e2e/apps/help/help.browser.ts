import { expect, test } from "@playwright/test";
import { releaseManifest } from "../../release-document";

test("the isolated Help publication loads only its own General index", async ({ page, baseURL }) => {
  const indexes: string[] = [];
  page.on("request", (request) => {
    if (request.url().endsWith("/help/index.json")) indexes.push(request.url());
  });
  await page.route("**/api/session/permissions", (route) => route.fulfill({ json: { role: "guest" } }));
  await page.goto("/help");
  expect((await releaseManifest(page)).apps.map(({ id }) => id)).toEqual(["help"]);
  const main = page.getByRole("main");
  await expect(main.getByRole("heading", { name: "Help", level: 1 })).toBeVisible();
  const general = main.getByRole("region", { name: "General" });
  await expect(general.getByRole("listitem").first()).toBeVisible();
  expect(indexes).toEqual([`${baseURL}/published/owner/help/help/index.json`]);
  await expect(main.getByRole("alert")).toHaveCount(0);
  await expect(main.getByRole("region")).toHaveCount(1);
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(general.getByRole("listitem").first()).toBeInViewport({ ratio: 1 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});

test("a redirect away from the installation fails locally and the index can be retried", async ({ page }) => {
  const external: string[] = [];
  await page.route("https://example.org/**", (route) => {
    external.push(route.request().url());
    return route.abort();
  });
  await page.route("**/api/session/permissions", (route) => route.fulfill({ json: { role: "guest" } }));
  await page.route(
    "**/help/index.json",
    (route) => route.fulfill({ status: 302, headers: { location: "https://example.org/help/index.json" } }),
    { times: 1 },
  );
  await page.goto("/help");
  const group = page.getByRole("region", { name: "General" });
  await expect(group.getByRole("alert")).toBeVisible();
  expect(external).toEqual([]);
  await group.getByRole("button", { name: "Try again" }).click();
  await expect(group.getByRole("listitem").first()).toBeVisible();
  await expect(group.getByRole("alert")).toHaveCount(0);
});

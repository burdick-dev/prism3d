import { expect, test } from "@playwright/test";
import { releaseManifest } from "../../release-document";

test("Help contents fold without hiding cards or search results and open for the current article", async ({ page }) => {
  await page.setViewportSize({ width: 1356, height: 844 });
  await page.route("**/api/session/permissions", (route) => route.fulfill({ json: { role: "guest" } }));
  await page.goto("/help");
  const contents = page.getByRole("navigation", { name: "Help contents" });
  const general = contents.getByText("General", { exact: true });
  const topic = contents.getByRole("link", { name: "Find your way around Prism3D" });
  const card = page.getByRole("region", { name: "General" });
  await expect(card.getByRole("listitem").first()).toBeVisible();
  await expect(topic).toBeHidden();
  await general.press("Enter");
  await expect(topic).toBeVisible();
  await general.click();
  await expect(topic).toBeHidden();
  await expect(card).toBeVisible();
  await page.getByRole("searchbox").fill("sidebar");
  await page.getByRole("link", { name: "Find your way around Prism3D · General" }).click();
  await expect(topic).toHaveAttribute("aria-current", "page");
  await expect(topic).toBeVisible();
  await general.press("Space");
  await expect(topic).toBeHidden();
  await expect(page.getByRole("article")).toBeVisible();
  const search = page.getByRole("searchbox");
  await search.fill("sidebar");
  await expect(page.getByRole("status")).toBeVisible();
  await search.clear();
  await expect(page.getByRole("article")).toBeVisible();
  await expect(topic).toBeHidden();
});

for (const width of [1356, 390]) {
  test(`Help keyboard search opens an article and returns to its group at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.route("**/api/session/permissions", (route) => route.fulfill({ json: { role: "guest" } }));
    await page.goto("/help");
    const search = page.getByRole("searchbox");
    await search.fill("sidebar");
    const result = page.getByRole("link", { name: "Find your way around Prism3D · General" });
    await expect(result).toHaveAttribute("href", "/help/help/workshop");
    await expect(result).toHaveCSS("padding-block", "32px");
    await expect(result).toBeInViewport({ ratio: 1 });
    expect(await result.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
    await search.press("Enter");
    await expect(page).toHaveURL("/help/help/workshop");
    await expect(page.getByRole("article").getByRole("heading", { level: 2 }).first()).toBeVisible();
    await expect(page.getByRole("searchbox")).toHaveCount(width === 390 ? 0 : 1);
    await expect(page.getByRole("navigation", { name: "Help contents" })).toHaveCount(width === 390 ? 0 : 1);
    const back = page.getByRole("link", { name: /General$/ });
    await expect(back).toHaveCSS("border-radius", "999px");
    await back.click();
    await expect(page).toHaveURL("/help#group-help");
    await expect(page.getByRole("region", { name: "General" })).toBeInViewport();
    await search.fill("unpublished");
    await expect(result).toHaveCount(0);
    await expect(page.getByRole("status")).toBeVisible();
    await search.clear();
    await expect(page.getByRole("region", { name: "General" })).toBeVisible();
  });
}

test("a missing phone bookmark has one local search box and an explicit link to public docs", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.route("**/api/session/permissions", (route) => route.fulfill({ json: { role: "guest" } }));
  await page.goto("/help/absent/old");
  const docs = page.getByRole("link", { name: "Docs on prism3d.app", exact: true });
  await expect(docs).toHaveAttribute("href", "https://prism3d.app/docs/");
  await expect(docs).toHaveCSS("text-decoration-line", "underline");
  const box = page.getByRole("searchbox");
  await box.fill("sidebar");
  await expect(page.getByRole("link", { name: "Find your way around Prism3D · General" })).toHaveAttribute(
    "href",
    "/help/help/workshop",
  );
  await expect(box).toBeFocused();
});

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

test("a redirect away from the installation fails locally and the index can be retried", async ({ page, baseURL }) => {
  const external: string[] = [];
  const other = `http://localhost:${new URL(baseURL ?? page.url()).port}`;
  page.on("request", (request) => {
    if (new URL(request.url()).origin === other) external.push(request.url());
  });
  await page.route("**/api/session/permissions", (route) => route.fulfill({ json: { role: "guest" } }));
  await page.route(
    "**/help/index.json",
    (route) => route.fulfill({ status: 302, headers: { location: `${other}/help/index.json` } }),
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

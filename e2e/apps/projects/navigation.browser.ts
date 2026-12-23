import { expect } from "@playwright/test";
import { answerDestinations, libraryApi, test } from "./fixtures";

test("a mobile Workspace bookmark keeps its address and restores Browse Library focus on Back", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const bookmark = "/projects/workspace?from=bookmark";
  const publication = page.waitForResponse("**/published/owner/projects/elements/projects-page.js");
  await page.goto(bookmark);
  expect((await publication).status()).toBe(200);
  const workspace = page.getByRole("heading", { name: "Workspace", level: 1 });
  await expect(workspace).toBeVisible();
  await page.reload();
  await expect(page).toHaveURL(bookmark);
  await expect(page.locator("prism3d-frame,settings-page")).toHaveCount(0);
  await expect(page.getByRole("navigation", { name: "Main", exact: true })).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Production Queue", exact: true })).toHaveCount(0);
  await expect(page.getByRole("link", { name: "My Designs", exact: true })).toHaveAttribute("aria-current", "page");
  const browse = page.getByRole("link", { name: "Browse Library" });
  await browse.click();
  await expect(page).toHaveURL("/library");
  await expect(page.getByRole("link", { name: "Projects", exact: true })).toHaveAttribute("aria-current", "page");
  await page.goBack();
  await expect(page).toHaveURL(bookmark);
  await expect(browse).toBeFocused();
  await page.goForward();
  await expect(page.getByRole("heading", { name: "Library", level: 1 })).toBeVisible();
});

test("an expired Library import session offers the precise bookmark as its sign-in return", async ({ page }) => {
  const bookmark = "/library/import?source=listing";
  await answerDestinations(page);
  let expired = true;
  await page.route(`**${libraryApi}`, (route) => (expired ? route.fulfill({ status: 401 }) : route.fallback()));
  await page.goto(bookmark);
  await expect(page.getByRole("alert")).toHaveAttribute("data-error", "sign_in");
  await expect(page.getByRole("link", { name: "Sign in", exact: true })).toHaveAttribute(
    "href",
    "/login?next=%2Flibrary%2Fimport%3Fsource%3Dlisting",
  );
  await expect(page.getByRole("form", { name: "Import 3MF" })).toHaveCount(0);
  expired = false;
  await page.reload();
  await expect(page).toHaveURL(bookmark);
  await expect(page.getByRole("form", { name: "Import 3MF" })).toBeVisible();
});

test("Discover without a search provider leaves Library available and links to its Settings destination", async ({
  page,
}) => {
  await page.route("**/api/projects/discover/settings", (route) =>
    route.fulfill({ json: { providers: [], credentials_available: true, communities: [] } }),
  );
  await page.goto("/library");
  await page.getByRole("link", { name: "Discover", exact: true }).click();
  await expect(page).toHaveURL("/library/discover");
  await page.reload();
  await expect(page.getByRole("heading", { name: "Discover needs a search provider" })).toBeVisible();
  await expect(
    page.getByRole("navigation", { name: "Library" }).getByRole("link", { name: "Discover" }),
  ).toHaveAttribute("aria-current", "page");
  await expect(page.getByRole("link", { name: "Open Library settings" })).toHaveAttribute(
    "href",
    "/settings?category=projects",
  );
  await page.getByRole("navigation", { name: "Library" }).getByRole("link", { name: "Projects" }).click();
  await expect(page).toHaveURL("/library");
  await expect(page.getByRole("link", { name: "Projects", exact: true })).toHaveAttribute("aria-current", "page");
  await expect(page.getByRole("link", { name: "Add to Library" })).toBeVisible();
});

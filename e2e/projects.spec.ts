import { expect, test } from "@playwright/test";
import { expectDefaultLocalLibrary } from "./projects-release-storage";
import { required } from "./required";
import { signIn } from "./sign-in";

test("Projects redirects unsigned visitors to sign-in and preserves the destination", async ({ request }) => {
  const response = await request.get("/projects?view=list", { maxRedirects: 0 });
  expect(response.status()).toBe(302);
  const login = await request.get(required(response.headers()["location"], "a redirect to sign-in"), {
    maxRedirects: 0,
  });
  expect(login.status()).toBe(303);
  const url = new URL(required(login.headers()["location"], "a redirect to the login page"), login.url());
  expect(url.pathname).toBe("/login");
  expect(url.searchParams.get("next")).toBe("/projects?view=list");
});

test("the project API refuses a profile header without a Prism3D session", async ({ request }) => {
  const refused = await request.get("/api/projects/health", {
    headers: { "X-Prism3D-Profile": "d4464fe5-f670-41c5-a3a0-becd71e938ff" },
  });
  expect(refused.status()).toBe(401);
});

test("Library explains sign-in even if the web bundle fails to load", async ({ page }) => {
  await page.route("**/assets/*.js", (route) => route.abort());
  await page.goto("/library");
  await expect(page.getByText(/Library requires sign-in/)).toBeVisible();
  await expect(page.getByRole("link", { name: "Back to workshop" })).toHaveAttribute("href", "/");
});

test("a signed-out Library bookmark returns to the import page after sign-in", async ({ page }) => {
  const bookmark = "/library/import?source=listing";
  await page.goto(bookmark);
  await expect(page.getByText(/Library requires sign-in/)).toBeVisible();
  await page.getByRole("link", { name: "Continue with Sandbox" }).click();
  await expect(page).toHaveURL(bookmark);
  await expect(page.getByRole("heading", { name: "Import 3MF" })).toBeVisible();
});

test("a protected Workspace bookmark returns to My Designs and keeps mobile history", async ({ page }) => {
  const bookmark = "/projects/workspace?from=bookmark";
  await page.goto(bookmark);
  await page.getByRole("link", { name: "Continue with Sandbox" }).click();
  await expect(page).toHaveURL(bookmark);
  await expect(page.getByRole("heading", { name: "Workspace", level: 1 })).toBeVisible();
  await page.reload();
  await page.setViewportSize({ width: 390, height: 844 });
  const menu = page.getByRole("button", { name: "Menu", exact: true });
  const main = page.getByRole("navigation", { name: "Main" });
  await menu.click();
  await expect(main.getByRole("link", { name: "Workspace" })).toHaveAttribute("aria-current", "page");
  await page.keyboard.press("Escape");
  await expect(menu).toBeFocused();
  const browse = page.getByRole("link", { name: "Browse Library" });
  await browse.click();
  await expect(page).toHaveURL("/library");
  await expect(page.getByRole("link", { name: "Projects", exact: true })).toHaveAttribute("aria-current", "page");
  await page.goBack();
  await expect(page).toHaveURL(bookmark);
  await expect(browse).toBeFocused();
  await page.goForward();
  await expect(page.getByRole("heading", { name: "Library", level: 1 })).toBeVisible();
  await menu.click();
  await main.getByRole("link", { name: "Workspace" }).click();
  await expect(page).toHaveURL("/workspace");
  await expect(page.getByRole("link", { name: "My Designs" })).toBeVisible();
  await expect(main).toBeHidden();
});

test("Discover and its settings use the existing Prism3D sign-in", async ({ page }) => {
  await signIn(page);
  await expectDefaultLocalLibrary(page);
  await page.getByRole("link", { name: "Library", exact: true }).click();
  await expect(page).toHaveURL("/library");
  await page.getByRole("link", { name: "Discover", exact: true }).click();
  await expect(page).toHaveURL("/library/discover");
  await page.reload();
  await expect(page.getByRole("heading", { name: "Discover needs a search provider" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Library", exact: true })).toBeVisible();
  await page.getByRole("link", { name: "Open Library settings" }).click();
  await expect(page).toHaveURL("/settings?category=projects");
  await expect(page.getByRole("heading", { name: "Search providers" })).toBeVisible();
  await expect(page.getByText("Brave Search", { exact: true })).toBeVisible();
  await expect(page.getByText("Tavily", { exact: true })).toBeVisible();

  const add = page.getByRole("button", { name: "Add community", exact: true });
  const form = page.locator("form").filter({ has: add });
  await form.getByRole("textbox", { name: "Name", exact: true }).fill("Model club");
  await form.getByRole("textbox", { name: "Domain", exact: true }).fill("models.example");
  await add.click();
  const remove = page.getByRole("button", { name: "Remove Model club" });
  await expect(remove).toBeVisible();
  await remove.click();
  await expect(remove).toHaveCount(0);
  await expect(page.getByText("Community removed.", { exact: true })).toBeVisible();
});

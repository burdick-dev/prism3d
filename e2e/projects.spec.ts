import { expect, test } from "@playwright/test";
import { signIn } from "./sign-in";

test("Projects redirects unsigned visitors to sign-in and preserves the destination", async ({ request }) => {
  const response = await request.get("/projects?view=list", { maxRedirects: 0 });
  expect(response.status()).toBe(302);
  const login = await request.get(response.headers().location, { maxRedirects: 0 });
  expect(login.status()).toBe(303);
  const url = new URL(login.headers().location, login.url());
  expect(url.pathname).toBe("/login");
  expect(url.searchParams.get("next")).toBe("/projects?view=list");
});

test("the project API refuses a profile header without a Prism3D session", async ({ request }) => {
  const refused = await request.get("/api/projects/health", {
    headers: { "X-Prism3D-Profile": "d4464fe5-f670-41c5-a3a0-becd71e938ff" },
  });
  expect(refused.status()).toBe(401);
});

test("Discover and its settings use the existing Prism3D sign-in", async ({ page }) => {
  await signIn(page);
  await page.getByRole("link", { name: "Projects", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Set up Discover" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Library", exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: "Open Discover settings" })).toHaveCount(0);

  await page.goto("/settings");
  await expect(page.getByRole("heading", { name: "Search provider" })).toBeVisible();
  await expect(page.getByRole("option", { name: "Brave Search" })).toHaveCount(1);
  await expect(page.getByRole("option", { name: "Mojeek" })).toHaveCount(1);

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

test("Discover shows a served thumbnail and keeps the original listing if it fails", async ({ page }) => {
  await signIn(page);
  await page.route("**/api/projects/discover/settings", (route) =>
    route.fulfill({
      json: {
        provider: "brave",
        providers: [{ id: "brave", name: "Brave Search" }],
        has_api_key: true,
        key_needs_replacement: false,
        credentials_available: true,
        communities: [{ domain: "printables.com", name: "Printables", custom: false }],
      },
    }),
  );
  const preview = "https://imgs.search.brave.com/fixture-globe";
  const unavailable = "https://imgs.search.brave.com/unavailable-fixture";
  await page.route("https://imgs.search.brave.com/**", (route) =>
    route.request().url() === preview
      ? route.fulfill({
          contentType: "image/svg+xml",
          body: '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="32" cy="32" r="30"/></svg>',
        })
      : route.fulfill({ status: 404 }),
  );
  const listing = "https://www.printables.com/model/123";
  await page.route("**/api/projects/discover/search", (route) =>
    route.fulfill({
      json: {
        results: [
          { title: "Globe", url: listing, domain: "printables.com", snippet: null, thumbnail_url: preview },
          {
            title: "Globe stand",
            url: "https://www.printables.com/model/456",
            domain: "printables.com",
            snippet: null,
            thumbnail_url: unavailable,
          },
        ],
      },
    }),
  );
  await page.goto("/projects/");
  await page.getByRole("searchbox", { name: "Search model sites" }).fill("globe");
  const failedImageRequested = page.waitForResponse(unavailable);
  await page.getByRole("button", { name: "Search", exact: true }).click();
  const globe = page.getByRole("article", { name: "Globe", exact: true });
  const image = globe.getByAltText("");
  await expect(image).toBeVisible();
  await expect(image).toHaveJSProperty("naturalWidth", 64);
  await expect(globe.getByRole("link", { name: /open on site/i })).toHaveAttribute("href", listing);

  await failedImageRequested;
  const stand = page.getByRole("article", { name: "Globe stand" });
  await expect(stand.getByAltText("")).toHaveCount(0);
  await expect(stand.getByRole("link", { name: /open on site/i })).toBeVisible();
});

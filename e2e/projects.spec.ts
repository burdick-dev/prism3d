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
  await page.getByRole("button", { name: "Discover", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Search provider" })).toBeVisible();
  await expect(page.getByRole("option", { name: "Brave Search" })).toHaveCount(1);
  await expect(page.getByRole("option", { name: "Mojeek" })).toHaveCount(1);
});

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

test("the project API trusts a session, not a profile header from the browser", async ({ page }) => {
  const path = "/api/projects/health";
  const refused = await page.request.get(path, {
    headers: { "X-Prism3D-Profile": "d4464fe5-f670-41c5-a3a0-becd71e938ff" },
  });
  expect(refused.status()).toBe(401);

  await signIn(page);
  const accepted = await page.request.get(path, {
    headers: { "X-Prism3D-Profile": "not-a-profile" },
  });
  expect(accepted.status()).toBe(200);
  expect(await accepted.text()).toBe("ok");
});

import { expect, test } from "@playwright/test";
import { signIn } from "./sign-in";

// The proxy forwards /api/filament/ only when prism3d lets the caller in (ADR 0015).
test("the filament service answers a signed-in person and refuses anyone else", async ({
  page,
  playwright,
  baseURL,
}) => {
  await signIn(page);
  const signedIn = await page.request.get("/api/filament/health");
  expect(signedIn.status()).toBe(200);
  expect(await signedIn.text()).toBe("ok");

  const stranger = await playwright.request.newContext({ baseURL });
  const refused = await stranger.get("/api/filament/health");
  expect(refused.status()).toBe(401);
  await stranger.dispose();
});

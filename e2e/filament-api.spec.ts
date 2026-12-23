import { expect, test } from "@playwright/test";
import { signIn } from "./sign-in";

// The public Filament API accepts its own tokens instead of a workshop session (ADR 0021).
// Global setup requires sign-in, so the API is offered here.
test("the public API takes a client token and records the real caller address", async ({
  page,
  playwright,
  baseURL,
}) => {
  const stranger = await playwright.request.newContext({ ...(baseURL === undefined ? {} : { baseURL }) });
  expect((await stranger.get("/api/filament/clients")).status()).toBe(401);
  const forged = await stranger.get("/api/filament/clients", {
    headers: { "X-Prism3D-Profile": "d4464fe5-f670-41c5-a3a0-becd71e938ff" },
  });
  expect(forged.status()).toBe(401);

  await signIn(page);
  const registered = await page.request.post("/api/filament/clients", {
    data: { name: `Scale ${Date.now()}`, scopes: ["spools:read", "condition:write"] },
  });
  expect(registered.status()).toBe(201);
  const client = await registered.json();

  const asked = await stranger.post("/api/filament/v1/token", {
    form: { grant_type: "client_credentials", client_id: client.id, client_secret: client.secret },
  });
  expect(asked.status()).toBe(200);
  const token = await asked.json();
  expect(token.token_type).toBe("Bearer");
  expect(token.scope).toBe("spools:read condition:write");

  const seen = await page.request.get("/api/filament/trusted-proxies");
  expect(seen.status()).toBe(200);
  const peer: unknown = (await seen.json()).seen_from;
  const claimedAddress = "198.51.100.43";
  expect(peer).toEqual(expect.any(String));
  expect(peer).not.toBe(claimedAddress);

  const spools = await stranger.get("/api/filament/v1/spools", {
    headers: {
      Authorization: `Bearer ${token.access_token}`,
      "X-Prism3D-Client-Address": claimedAddress,
      "X-Prism3D-Forwarded-For": claimedAddress,
      "X-Forwarded-For": claimedAddress,
    },
  });
  expect(spools.status()).toBe(200);
  const listed = await page.request.get("/api/filament/clients");
  expect(listed.status()).toBe(200);
  expect(await listed.json()).toMatchObject({
    clients: expect.arrayContaining([expect.objectContaining({ id: client.id, last_address: peer })]),
  });

  expect((await page.request.delete(`/api/filament/clients/${client.id}`)).status()).toBe(204);
  const revoked = await stranger.post("/api/filament/v1/token", {
    form: { grant_type: "client_credentials", client_id: client.id, client_secret: client.secret },
  });
  expect(revoked.status()).toBe(401);
  expect((await revoked.json()).error).toBe("invalid_client");
  await stranger.dispose();
});

test("a client registered in Settings shows its secret once and can be revoked there", async ({ page }) => {
  await signIn(page);
  await page.goto("/settings?category=filament");
  const section = page.getByRole("region", { name: "Filament API clients" });
  await section.getByRole("button", { name: "Register a client" }).click();
  const name = `Kitchen scale ${Date.now()}`;
  await section.getByRole("textbox", { name: "Name" }).fill(name);
  await section.getByRole("checkbox", { name: "Condition: write" }).check();
  await section.getByRole("button", { name: "Register", exact: true }).click();

  const shown = section.getByRole("status");
  for (const value of ["client id", "secret", "token address"]) {
    await expect(shown.getByRole("button", { name: `Copy ${value}`, exact: true })).toBeVisible();
  }
  const tokenAddress = new URL("/api/filament/v1/token", page.url()).href;
  await expect(shown.getByText(tokenAddress, { exact: true })).toBeVisible();
  await section.getByRole("button", { name: "Done" }).click();
  await expect(shown).toHaveCount(0);

  await section.getByRole("button", { name: `Revoke ${name}` }).click();
  await page
    .getByRole("alertdialog", { name: `Revoke ${name}?` })
    .getByRole("button", { name: "Revoke" })
    .click();
  await expect(section.getByRole("button", { name: `Revoke ${name}` })).toHaveCount(0);
});

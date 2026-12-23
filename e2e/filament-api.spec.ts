import { expect, test } from "@playwright/test";
import { signIn } from "./sign-in";

// Workshop's gateway admits a sessionless client and forwards the trusted peer to Filament.
test("the Workshop gateway records the caller address for a public Filament client", async ({
  page,
  playwright,
  baseURL,
}) => {
  await signIn(page);
  const registered = await page.request.post("/api/filament/clients", {
    data: { name: "Gateway scale", scopes: ["spools:read"] },
  });
  expect(registered.status()).toBe(201);
  const client = await registered.json();
  const form = { grant_type: "client_credentials", client_id: client.id, client_secret: client.secret };
  const stranger = await playwright.request.newContext({
    ...(baseURL === undefined ? {} : { baseURL }),
    storageState: { cookies: [], origins: [] },
  });
  try {
    const seen = await page.request.get("/api/filament/trusted-proxies");
    await expect(seen).toBeOK();
    const peer: unknown = (await seen.json()).seen_from;
    const claimedAddress = "198.51.100.43";
    expect(peer).toEqual(expect.any(String));
    expect(peer).not.toBe(claimedAddress);

    const issued = await stranger.post("/api/filament/v1/token", { form });
    await expect(issued).toBeOK();
    const token = await issued.json();
    const spools = await stranger.get("/api/filament/v1/spools", {
      headers: {
        Authorization: `Bearer ${token.access_token}`,
        "X-Prism3D-Client-Address": claimedAddress,
        "X-Prism3D-Forwarded-For": claimedAddress,
        "X-Forwarded-For": claimedAddress,
      },
    });
    await expect(spools).toBeOK();
    const listed = await page.request.get("/api/filament/clients");
    await expect(listed).toBeOK();
    expect(await listed.json()).toMatchObject({
      clients: expect.arrayContaining([expect.objectContaining({ id: client.id, last_address: peer })]),
    });

    expect((await page.request.delete(`/api/filament/clients/${client.id}`)).status()).toBe(204);
    const revoked = await stranger.post("/api/filament/v1/token", { form });
    expect(revoked.status()).toBe(401);
    expect(await revoked.json()).toMatchObject({ error: "invalid_client" });
  } finally {
    await stranger.dispose();
  }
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

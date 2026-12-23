import { expect } from "@playwright/test";
import { test } from "./owner-session";

// The verified owner accepts a registered client's credentials, not a workshop session or a
// caller-supplied identity, and refuses the same client after revocation (ADR 0015, ADR 0021).
test("a client registered by a signed-in person gets a token without a session", async ({
  page,
  playwright,
  baseURL,
}) => {
  const stranger = await playwright.request.newContext({
    ...(baseURL === undefined ? {} : { baseURL }),
    storageState: { cookies: [], origins: [] },
  });
  try {
    expect((await stranger.get("/api/filament/clients")).status()).toBe(401);
    const forged = await stranger.get("/api/filament/clients", {
      headers: { "X-Prism3D-Profile": "d4464fe5-f670-41c5-a3a0-becd71e938ff" },
    });
    expect(forged.status()).toBe(401);

    const registered = await page.request.post("/api/filament/clients", {
      data: { name: "Scale fixture", scopes: ["spools:read", "condition:write"] },
    });
    expect(registered.status()).toBe(201);
    const client = await registered.json();
    const credentials = { grant_type: "client_credentials", client_id: client.id, client_secret: client.secret };
    const asked = await stranger.post("/api/filament/v1/token", { form: credentials });
    expect(asked.status()).toBe(200);
    const token = await asked.json();
    expect(token.token_type).toBe("Bearer");
    expect(token.scope).toBe("spools:read condition:write");

    expect((await page.request.delete(`/api/filament/clients/${client.id}`)).status()).toBe(204);
    const revoked = await stranger.post("/api/filament/v1/token", { form: credentials });
    expect(revoked.status()).toBe(401);
    expect((await revoked.json()).error).toBe("invalid_client");
  } finally {
    await stranger.dispose();
  }
});

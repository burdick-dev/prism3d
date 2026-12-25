import { type APIRequestContext, expect, type Page } from "@playwright/test";
import { openCatalogSpoolForm, saveCatalogSpool } from "./filament-inventory";
import { test } from "./owner-session";
import { remainingWeight } from "./spool-reading";

function field(answer: unknown, key: string): string {
  if (typeof answer === "object" && answer !== null) {
    const fields: Record<string, unknown> = { ...answer };
    const value = fields[key];
    if (typeof value === "string" && value.length > 0) return value;
  }
  throw new Error(`Missing client response field: ${key}`);
}

async function grant(caller: APIRequestContext, form: Record<string, string>, scope: string) {
  const asked = await caller.post("/api/filament/v1/token", { form });
  expect(asked.status()).toBe(200);
  const token: unknown = await asked.json();
  expect(field(token, "token_type")).toBe("Bearer");
  expect(field(token, "scope")).toBe(scope);
  return { Authorization: `Bearer ${field(token, "access_token")}` };
}

async function weighSpool(page: Page, caller: APIRequestContext, credentials: Record<string, string>) {
  await openCatalogSpoolForm(page);
  await page.getByRole("textbox", { name: "Starting weight" }).fill("840");
  const code = await saveCatalogSpool(page);
  const spool = `/api/filament/v1/spools/${code}`;
  const reader = await grant(caller, { ...credentials, scope: "spools:read" }, "spools:read");
  const weight = { value: 635, unit: "g" };
  const data = { weight, includes_spool: false };
  const refused = await caller.post(`${spool}/weighings`, { headers: reader, data });
  expect(refused.status()).toBe(403);
  expect(await refused.json()).toMatchObject({ type: "urn:prism3d:problem:scope" });
  const unchanged = await caller.get(spool, { headers: reader });
  expect(unchanged.status()).toBe(200);
  expect(await unchanged.json()).toMatchObject({ code, amount: { remaining: { value: 840, unit: "g" } } });

  const writer = await grant(caller, credentials, "spools:read condition:write");
  const weighed = await caller.post(`${spool}/weighings`, { headers: writer, data });
  expect(weighed.status()).toBe(200);
  expect(await weighed.json()).toMatchObject({ code, amount: { remaining: weight } });
  await page.reload();
  await expect(remainingWeight(page.getByRole("region", { name: "Weight" }))).toHaveAttribute("value", "635");
  return { spool, reader };
}

// The verified owner accepts a registered client's credentials, not a workshop session or a
// caller-supplied identity, and refuses the same client after revocation (ADR 0015, ADR 0021).
test("a sessionless scale needs write scope to weigh a spool and loses access on revocation", async ({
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
    const client: unknown = await registered.json();
    const id = field(client, "id");
    const credentials = { grant_type: "client_credentials", client_id: id, client_secret: field(client, "secret") };
    const { spool, reader } = await weighSpool(page, stranger, credentials);

    expect((await page.request.delete(`/api/filament/clients/${id}`)).status()).toBe(204);
    const denied = await stranger.get(spool, { headers: reader });
    expect(denied.status()).toBe(401);
    expect(await denied.json()).toMatchObject({ type: "urn:prism3d:problem:unauthorized" });
    const revoked = await stranger.post("/api/filament/v1/token", { form: credentials });
    expect(revoked.status()).toBe(401);
    expect(await revoked.json()).toMatchObject({ error: "invalid_client" });
  } finally {
    await stranger.dispose();
  }
});

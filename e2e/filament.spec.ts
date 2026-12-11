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
  const catalogue = await stranger.get("/api/filament/catalogue");
  expect(catalogue.status()).toBe(401);
  await stranger.dispose();
});

// The image carries the whole Open Filament Database snapshot, and every answer credits it.
test("the catalogue lists the Open Filament Database and opens a filament", async ({ page }) => {
  await signIn(page);
  const overview = await (await page.request.get("/api/filament/catalogue")).json();
  expect(overview.filament_count).toBeGreaterThan(1000);
  expect(overview.brand_count).toBeGreaterThan(100);
  expect(overview.attribution).toContain("Open Filament Database");
  expect(overview.materials[0].name).toBe("PLA");

  const search = await page.request.get("/api/filament/catalogue/filaments", {
    params: { q: "bambu basic", material: "PLA", limit: "5" },
  });
  expect(search.status()).toBe(200);
  const results = await search.json();
  expect(results.attribution).toBe(overview.attribution);
  expect(results.total).toBeGreaterThan(0);
  const card = results.filaments[0];
  expect(card.brand).toBe("Bambu Lab");
  expect(card.material).toBe("PLA");

  const detail = await (await page.request.get(`/api/filament/catalogue/filaments/${card.id}`)).json();
  expect(detail.attribution).toBe(overview.attribution);
  expect(detail.filament.id).toBe(card.id);
  expect(detail.filament.colours.length).toBe(card.colour_count);

  const unknown = await page.request.get("/api/filament/catalogue/filaments/no-such-filament");
  expect(unknown.status()).toBe(404);
});

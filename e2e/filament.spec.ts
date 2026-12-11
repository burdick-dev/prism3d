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

// The filament app at /filament (ADR 0008): the shell links there, and a card opens its filament.
test("the filament app searches the catalogue and opens a filament", async ({ page }) => {
  await signIn(page);
  await page.getByRole("link", { name: "Filament", exact: true }).click();
  await expect(page).toHaveURL(/\/filament\/catalogue$/);
  await expect(page.getByRole("heading", { level: 1, name: "Filament" })).toBeVisible();
  await expect(
    page.getByText(/^Every filament in the Open Filament Database: [\d,]+ from [\d,]+ brands\.$/),
  ).toBeVisible();

  await page.getByRole("searchbox", { name: "Search the catalogue" }).fill("bambu basic");
  await page.getByRole("group", { name: "Material" }).getByRole("button", { name: "PLA", exact: true }).click();
  await expect(page).toHaveURL(/\?q=bambu\+basic&material=PLA$/);
  const first = page.getByRole("listitem").first().getByRole("heading", { level: 2 });
  const name = await first.textContent();
  await first.getByRole("link").click();

  await expect(page.getByRole("heading", { level: 1, name: name ?? "" })).toBeVisible();
  await expect(page.getByRole("region", { name: "Colours" })).toBeVisible();
  await page.goBack();
  await expect(page).toHaveURL(/\?q=bambu\+basic&material=PLA$/);
});

// The app itself, not only its API, is behind sign-in. With one provider, the sandbox signs the
// stranger in without asking, so sign-in hands them straight back to the page they opened.
test("opening the filament app signed out goes through sign-in and back", async ({ page, browser }) => {
  await signIn(page);
  const stranger = await browser.newContext();
  const visit = await stranger.newPage();
  const search = "/filament/catalogue?q=bambu+basic&material=PLA";
  const answer = await visit.request.get(search, { maxRedirects: 0 });
  expect(answer.status()).toBe(302);
  expect(answer.headers().location).toBe(`/login/return${search}`);
  await visit.goto(search);
  await expect(visit).toHaveURL(/\/filament\/catalogue\?q=bambu\+basic&material=PLA$/);
  await expect(visit.getByRole("heading", { level: 1, name: "Filament" })).toBeVisible();
  await stranger.close();
});

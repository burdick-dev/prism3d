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

// The filament app at /filament (ADR 0008): the shell links to my spools, and a catalogue card
// opens its filament.
test("the filament app searches the catalogue and opens a filament", async ({ page }) => {
  await signIn(page);
  await page.getByRole("link", { name: "Filament", exact: true }).click();
  await expect(page).toHaveURL(/\/filament\/spools$/);
  await page.getByRole("link", { name: "Catalogue", exact: true }).click();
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

// A spool added from a filament's colour shows on its own page and in my spools (#123 step 5.2).
test("a person adds a spool from the catalogue and finds it in my spools", async ({ page }) => {
  await signIn(page);
  await page.goto("/filament/catalogue?q=bambu+basic&material=PLA");
  await page.getByRole("listitem").first().getByRole("heading", { level: 2 }).getByRole("link").click();
  const colours = page.getByRole("region", { name: "Colours" });
  const add = colours.getByRole("link", { name: /^Add a spool of / }).first();
  const colour = ((await add.getAttribute("aria-label")) ?? "").replace("Add a spool of ", "");
  await add.click();

  await expect(page.getByRole("heading", { level: 1, name: "Add a spool" })).toBeVisible();
  const lot = `E2E-${Date.now()}`;
  await page.getByRole("textbox", { name: "Seller" }).fill("Bambu Lab");
  await page.getByRole("textbox", { name: "Lot" }).fill(lot);
  await page.getByRole("button", { name: "Save" }).click();

  await expect(page).toHaveURL(/\/filament\/spools\/\d+$/);
  await expect(page.getByRole("heading", { level: 1, name: colour })).toBeVisible();
  await expect(page.getByRole("region", { name: "Details" }).getByText(lot)).toBeVisible();
  const number = page.url().split("/").at(-1);

  await page.getByRole("link", { name: "← My spools" }).click();
  await page.getByRole("searchbox", { name: "Find a spool" }).fill(`#${number}`);
  await expect(page.getByRole("listitem")).toHaveCount(1);
  await expect(page.getByRole("link", { name: colour, exact: true })).toBeVisible();
});

test("a person weighs a spool, uses it up, finds it under used up, and puts it back", async ({ page }) => {
  await signIn(page);
  await page.goto("/filament/catalogue?q=bambu+basic&material=PLA");
  await page.getByRole("listitem").first().getByRole("heading", { level: 2 }).getByRole("link").click();
  await page
    .getByRole("region", { name: "Colours" })
    .getByRole("link", { name: /^Add a spool of / })
    .first()
    .click();
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page).toHaveURL(/\/filament\/spools\/\d+$/);
  const number = page.url().split("/").at(-1);

  const weigh = page.getByRole("form", { name: "Update weight" });
  // The catalogue gives this colour no empty-spool weight, so only what is left can be set.
  await weigh.getByLabel(/what is left/i).fill("640");
  await weigh.getByRole("button", { name: "Save" }).click();
  const history = page.getByRole("region", { name: "History" });
  await expect(history.getByText(/^Weight \d+ → 640 g$/)).toBeVisible();

  await page.getByRole("region", { name: "Details" }).getByRole("button", { name: "Edit" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Mark as used up" }).click();
  await expect(page.getByText(/^Used up on /)).toBeVisible();
  await expect(history.getByText("Used up and archived")).toBeVisible();

  await page.getByRole("link", { name: "← My spools" }).click();
  await page.getByRole("button", { name: /^Used up · \d+$/ }).click();
  await page
    .getByRole("region", { name: "Used up" })
    .getByRole("link", { name: new RegExp(`^#${number} `) })
    .click();

  await page.getByRole("button", { name: "Not used up after all" }).click();
  await page.getByRole("form", { name: "Not used up after all" }).getByLabel("Or set what is left").fill("200");
  await page.getByRole("button", { name: "Put back" }).click();
  await expect(page.getByRole("button", { name: "Update weight" })).toBeVisible();
  await expect(history.getByText("Not used up after all")).toBeVisible();
});

test("a person adds a shelf and a dryer, moves a spool between them, and returns it home", async ({ page }) => {
  await signIn(page);
  const stamp = Date.now();
  const shelf = `E2E shelf ${stamp}`;
  const dryer = `E2E dryer ${stamp}`;
  await page.goto("/filament/places");
  for (const [name, kind] of [
    [shelf, "Storage"],
    [dryer, "Dryer"],
  ]) {
    await page.getByRole("button", { name: "Add a place" }).click();
    const dialog = page.getByRole("dialog", { name: "Add a place" });
    await dialog.getByLabel("Name").fill(name);
    await dialog.getByRole("button", { name: kind, exact: true }).click();
    await dialog.getByRole("button", { name: "Add place" }).click();
    await expect(page.getByRole("region", { name })).toBeVisible();
  }

  await page.goto("/filament/catalogue?q=bambu+basic&material=PLA");
  await page.getByRole("listitem").first().getByRole("heading", { level: 2 }).getByRole("link").click();
  await page
    .getByRole("region", { name: "Colours" })
    .getByRole("link", { name: /^Add a spool of / })
    .first()
    .click();
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page).toHaveURL(/\/filament\/spools\/\d+$/);
  const number = page.url().split("/").at(-1);

  const where = page.getByRole("region", { name: "Where it is" });
  // The first move is held on its way: Escape and Cancel leave its dialog open until it lands.
  let release = () => {};
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route(/\/api\/filament\/spools\/\d+\/place$/, async (route) => {
    await held;
    await route.continue();
  });
  for (const name of [shelf, dryer]) {
    await where.getByRole("button", { name: "Move" }).click();
    const move = page.getByRole("dialog", { name: /^Move #/ });
    await move.getByRole("radio", { name: new RegExp(name) }).check();
    await move.getByRole("button", { name: "Move", exact: true }).click();
    if (name === shelf) {
      await expect(move.getByRole("button", { name: "Moving…" })).toBeVisible();
      await page.keyboard.press("Escape");
      await expect(move).toBeVisible();
      await expect(move.getByRole("button", { name: "Cancel" })).toBeDisabled();
      release();
      await expect(move).toBeHidden();
    }
    await expect(where.getByText(name, { exact: true })).toBeVisible();
  }
  await page.unroute(/\/api\/filament\/spools\/\d+\/place$/);
  await where.getByRole("button", { name: `Return to ${shelf}` }).click();
  await expect(where.getByText(shelf, { exact: true })).toBeVisible();
  await expect(page.getByRole("region", { name: "History" }).getByText(`Moved ${dryer} → ${shelf}`)).toBeVisible();

  await page.goto("/filament/places");
  await expect(
    page.getByRole("region", { name: shelf }).getByRole("link", { name: new RegExp(`^#${number} `) }),
  ).toBeVisible();
});

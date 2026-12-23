import { readFile } from "node:fs/promises";
import { basename, extname } from "node:path";
import { expect, type Page, test } from "@playwright/test";
import { required } from "./required";
import { signIn } from "./sign-in";

/** Opens the first Bambu Lab Basic PLA's first color and starts adding a spool of it. */
async function addSpoolOfFirstColor(page: Page): Promise<{ color: string; colorPage: string }> {
  await page.goto("/filament/catalog?q=bambu+basic&material=PLA");
  await page.getByRole("listitem").first().getByRole("heading", { level: 2 }).getByRole("link").click();
  const tile = page.getByRole("region", { name: "Colors" }).getByRole("link").first();
  const color = (await tile.textContent()) ?? "";
  await tile.click();
  await expect(page.getByRole("heading", { level: 1, name: color })).toBeVisible();
  const colorPage = page.url();
  await page.getByRole("link", { name: "Add a spool", exact: true }).click();
  return { color, colorPage };
}

// The proxy preserves the cookie on /api/filament/ so the Host can admit the session locally.
test("the bundled Filament API answers a signed-in person and refuses anyone else", async ({
  page,
  playwright,
  baseURL,
}) => {
  await signIn(page);
  const signedIn = await page.request.get("/api/filament/health");
  expect(signedIn.status()).toBe(200);
  expect(await signedIn.text()).toBe("ok");

  const stranger = await playwright.request.newContext({ ...(baseURL === undefined ? {} : { baseURL }) });
  const refused = await stranger.get("/api/filament/health");
  expect(refused.status()).toBe(401);
  const catalog = await stranger.get("/api/filament/catalog");
  expect(catalog.status()).toBe(401);
  await stranger.dispose();
});

// The image carries the whole published filament catalog, and every answer credits it.
test("the catalog lists the Open Filament Database and opens a filament", async ({ page }) => {
  await signIn(page);
  const catalog = await page.request.get("/api/filament/catalog");
  await expect(catalog).toBeOK();
  const overview = await catalog.json();
  expect(overview.filament_count).toBeGreaterThan(1000);
  expect(overview.brand_count).toBeGreaterThan(100);
  expect(overview.materials[0].name).toBe("PLA");
  await page.goto("/filament/catalog");
  const credit = page.locator("footer.attribution").getByRole("link", { name: "https://openfilamentdatabase.org" });
  await expect(credit).toBeVisible();
  const href = await credit.getAttribute("href");
  const source = new URL(required(href ?? undefined, "the catalog source URL"));
  expect(source.origin).toBe("https://openfilamentdatabase.org");

  const search = await page.request.get("/api/filament/catalog/filaments", {
    params: { q: "bambu basic", material: "PLA", limit: "5" },
  });
  expect(search.status()).toBe(200);
  const results = await search.json();
  expect(results.attribution).toBe(overview.attribution);
  expect(results.total).toBeGreaterThan(0);
  const card = results.filaments[0];
  expect(card.brand).toBe("Bambu Lab");
  expect(card.material).toBe("PLA");

  const detail = await (await page.request.get(`/api/filament/catalog/filaments/${card.id}`)).json();
  expect(detail.attribution).toBe(overview.attribution);
  expect(detail.filament.id).toBe(card.id);
  expect(detail.filament.colors.length).toBe(card.color_count);

  const unknown = await page.request.get("/api/filament/catalog/filaments/no-such-filament");
  expect(unknown.status()).toBe(404);
});

// The filament app at /filament (ADR 0008): the shell links to my spools, and a catalog card
// opens its filament.
test("the filament app searches the catalog and opens a filament", async ({ page }) => {
  await signIn(page);
  await page.getByRole("link", { name: "Filament", exact: true }).click();
  await expect(page).toHaveURL(/\/filament\/spools$/);
  await page.getByRole("link", { name: "Catalog", exact: true }).click();
  await expect(page).toHaveURL(/\/filament\/catalog$/);
  await expect(page.getByRole("heading", { level: 1, name: "Filament" })).toBeVisible();
  await expect(
    page.getByText(/^Every filament in the Open Filament Database: [\d,]+ from [\d,]+ brands\.$/),
  ).toBeVisible();

  await page.getByRole("searchbox", { name: "Search the catalog" }).fill("bambu basic");
  await page.getByRole("group", { name: "Material" }).getByRole("button", { name: "PLA", exact: true }).click();
  await expect(page).toHaveURL(/\?q=bambu\+basic&material=PLA$/);
  const first = page.getByRole("listitem").first().getByRole("heading", { level: 2 });
  const name = await first.textContent();
  await first.getByRole("link").click();

  await expect(page.getByRole("heading", { level: 1, name: name ?? "" })).toBeVisible();
  await expect(page.getByRole("region", { name: "Colors" })).toBeVisible();
  await page.goBack();
  await expect(page).toHaveURL(/\?q=bambu\+basic&material=PLA$/);
});

// The app itself, not only its API, is behind sign-in. The stranger chooses the sandbox beside the
// passkey offered, which signs them in without asking, and sign-in hands them back to the page
// they opened.
test("opening the filament app signed out goes through sign-in and back", async ({ page, browser }) => {
  await signIn(page);
  const stranger = await browser.newContext();
  const visit = await stranger.newPage();
  const search = "/filament/catalog?q=bambu+basic&material=PLA";
  const answer = await visit.request.get(search, { maxRedirects: 0 });
  expect(answer.status()).toBe(302);
  expect(answer.headers()["location"]).toBe(`/login/return${search}`);
  await visit.goto(search);
  await visit.getByRole("link", { name: "Continue with Sandbox" }).click();
  await expect(visit).toHaveURL(/\/filament\/catalog\?q=bambu\+basic&material=PLA$/);
  await expect(visit.getByRole("heading", { level: 1, name: "Filament" })).toBeVisible();
  await stranger.close();
});

// A spool added from a color's page shows on its own page, in my spools, and back on the color's
// page (#123 steps 5.2 and 5.5.3).
test("a person adds a spool from the catalog and finds it in my spools", async ({ page }) => {
  await signIn(page);
  const { color, colorPage } = await addSpoolOfFirstColor(page);

  await expect(page.getByRole("heading", { level: 1, name: "Add a spool" })).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Place" })).toHaveValue("Holding");
  const lot = `E2E-${Date.now()}`;
  await page.getByRole("textbox", { name: "Purchased from" }).fill("Bambu Lab");
  await page.getByRole("textbox", { name: "Lot" }).fill(lot);
  await page.getByRole("button", { name: "Save", exact: true }).click();

  await expect(page).toHaveURL(/\/filament\/spools\/[A-HJKMNP-Z2-9]{5}$/);
  await expect(page.getByRole("heading", { level: 1, name: color })).toBeVisible();
  await expect(page.getByRole("region", { name: "Purchase details" }).getByText(lot)).toBeVisible();
  await expect(page.getByRole("region", { name: "Where it is" }).getByText("Holding")).toBeVisible();
  const code = page.url().split("/").at(-1);

  await page.getByRole("link", { name: "← My spools" }).click();
  await page.getByRole("searchbox", { name: "Find a spool" }).fill(code?.toLowerCase() ?? "");
  await expect(page.getByRole("listitem")).toHaveCount(1);
  await expect(page.getByRole("link", { name: color, exact: true })).toBeVisible();
  await expect(page.getByRole("listitem").getByText("Holding")).toBeVisible();

  await page.goto(colorPage);
  await expect(
    page.getByRole("region", { name: "Your spools of this color" }).getByText(`· ${code}`, { exact: true }),
  ).toBeVisible();
});

/** The label preview drew: the service answered with a 320 × 240 dot image. */
async function expectPreview(page: Page, card: string) {
  const preview = page.getByRole("region", { name: card }).getByRole("img", { name: `${card} preview` });
  await expect.poll(() => preview.evaluate((image: HTMLImageElement) => image.naturalWidth)).toBe(320);
}

// The service draws each label (ADR 0017); its QR link opens the spool's page.
test("a person prints a spool's label and a color's label, and the label's link opens the spool", async ({ page }) => {
  await signIn(page);
  const { colorPage } = await addSpoolOfFirstColor(page);
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page).toHaveURL(/\/filament\/spools\/[A-HJKMNP-Z2-9]{5}$/);
  const spool = page.url();
  const code = spool.split("/").at(-1);

  const card = page.getByRole("region", { name: "Library label" });
  await expectPreview(page, "Library label");
  await card.getByRole("combobox", { name: "File type" }).selectOption("PDF");
  const saved = await card.getByRole("link", { name: "Download" }).getAttribute("href");
  const download = await page.request.get(saved ?? "");
  expect(download.status()).toBe(200);
  expect(download.headers()["content-type"]).toBe("application/pdf");
  // A saved label is an attachment named for what it labels: `<name>-label.pdf`.
  const [disposition, quoted] = required(download.headers()["content-disposition"], "a disposition").split(
    "; filename=",
  );
  expect(disposition).toBe("attachment");
  // The name is a quoted string, which JSON reads.
  const fileName: unknown = JSON.parse(required(quoted, "a file name"));
  if (typeof fileName !== "string") throw new Error("The label's file name is not text");
  expect(extname(fileName)).toBe(".pdf");
  const words = basename(fileName, ".pdf").split("-");
  expect(words.length).toBeGreaterThan(1);
  expect(words.at(-1)).toBe("label");

  await page.goto(colorPage);
  await expectPreview(page, "Catalog label");

  await page.goto(`/filament/s/${code}`);
  await expect(page).toHaveURL(spool);
});

test("a person weighs a spool, uses it up, finds it under used up, and puts it back", async ({ page }) => {
  await signIn(page);
  await addSpoolOfFirstColor(page);
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page).toHaveURL(/\/filament\/spools\/[A-HJKMNP-Z2-9]{5}$/);
  const code = page.url().split("/").at(-1);

  const weigh = page.getByRole("form", { name: "Update weight" });
  // The catalog gives this color no empty-spool weight, so only what is left can be set.
  await weigh.getByLabel(/what is left/i).fill("640");
  await weigh.getByRole("button", { name: "Save" }).click();
  const left = page.getByRole("region", { name: "Weight" }).getByLabel("Remaining weight");
  await expect(left).toHaveAttribute("value", "640");

  await page.getByRole("region", { name: "Purchase details" }).getByRole("button", { name: "Edit" }).click();
  await page.getByRole("dialog").getByText("Finished with it").click();
  await page.getByRole("dialog").getByRole("button", { name: "Mark as used up" }).click();
  await expect(page.getByText(/^Used up on /)).toBeVisible();

  await page.getByRole("link", { name: "← My spools" }).click();
  await page.getByRole("button", { name: /^Used up · \d+$/ }).click();
  const usedUpRow = page
    .getByRole("region", { name: "Used up" })
    .getByRole("listitem")
    .filter({ hasText: `· ${code}` })
    .getByRole("link");
  await expect(usedUpRow).toBeVisible();
  // Spools is not under a used-up spool's row: it shows the spools with filament left again.
  await page.getByRole("button", { name: /^Spools · \d+$/ }).click({ timeout: 5_000 });
  await expect(page).toHaveURL(/\/filament\/spools$/);
  await page.getByRole("button", { name: /^Used up · \d+$/ }).click();
  await usedUpRow.click();

  // Removed, it leaves Used up but its page still opens; Restore brings it back there.
  await page.getByRole("region", { name: "Used up" }).getByRole("button", { name: "Remove" }).click();
  const removed = page.getByRole("region", { name: "Removed" });
  await expect(removed.getByText(/^Removed on /)).toBeVisible();
  // The Used up chip hides at 0, so its list is read as the page reads it.
  const listed = await page.request.get("/api/filament/spools/used-up");
  const codes = ((await listed.json()) as { spools: { code: string }[] }).spools.map((spool) => spool.code);
  expect(codes).not.toContain(code);
  await removed.getByRole("button", { name: "Restore" }).click();
  await expect(page.getByText(/^Used up on /)).toBeVisible();

  await page.getByRole("button", { name: "Not used up after all" }).click();
  await page.getByRole("form", { name: "Not used up after all" }).getByLabel("Or set what is left").fill("200");
  await page.getByRole("button", { name: "Put back" }).click();
  await expect(page.getByRole("button", { name: "Update weight" })).toBeVisible();
  await expect(left).toHaveAttribute("value", "200");
  // Its prints and drying are its history; the changes made to it are not listed.
  await expect(page.getByRole("region", { name: "History" })).toHaveCount(0);
});

test("a person adds a shelf and a dryer, moves a spool between them, and returns it home", async ({ page }) => {
  await signIn(page);
  const stamp = Date.now();
  const shelf = `E2E shelf ${stamp}`;
  const dryer = `E2E dryer ${stamp}`;
  await page.goto("/filament/places");
  const places: [string, string][] = [
    [shelf, "Shelf"],
    [dryer, "Dryer"],
  ];
  for (const [name, kind] of places) {
    await page.getByRole("button", { name: "Add a place" }).click();
    const dialog = page.getByRole("dialog", { name: "Add a place" });
    await dialog.getByLabel("Name").fill(name);
    await dialog.getByRole("button", { name: kind, exact: true }).click();
    await dialog.getByRole("button", { name: "Add place" }).click();
    await expect(page.getByRole("region", { name })).toBeVisible();
  }

  await addSpoolOfFirstColor(page);
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page).toHaveURL(/\/filament\/spools\/[A-HJKMNP-Z2-9]{5}$/);
  const code = page.url().split("/").at(-1);

  const where = page.getByRole("region", { name: "Where it is" });
  // The first move is held on its way: Escape and Cancel leave its dialog open until it lands.
  let release = () => {};
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route(/\/api\/filament\/spools\/[A-HJKMNP-Z2-9]{5}\/place$/, async (route) => {
    await held;
    await route.continue();
  });
  for (const name of [shelf, dryer, "Holding"]) {
    await where.getByRole("button", { name: "Move" }).click();
    const move = page.getByRole("dialog", { name: /^Move spool [A-HJKMNP-Z2-9]{5}( \(.*\))?$/ });
    await move.getByRole("radio", { name }).check();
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
  await page.unroute(/\/api\/filament\/spools\/[A-HJKMNP-Z2-9]{5}\/place$/);
  await where.getByRole("button", { name: "Return to its home" }).click();
  await expect(where.getByText(shelf, { exact: true })).toBeVisible();

  await page.goto("/filament/places");
  await expect(page.getByRole("region", { name: shelf }).getByRole("link", { name: `· ${code}` })).toBeVisible();
});

// A place's code is on its page (#123 step 5.5.5); its QR link is that page's own address.
test("a person opens a shelf's code from Places and prints it", async ({ page }) => {
  await signIn(page);
  const shelf = `E2E code shelf ${Date.now()}`;
  await page.goto("/filament/places");
  await page.getByRole("button", { name: "Add a place" }).click();
  const dialog = page.getByRole("dialog", { name: "Add a place" });
  await dialog.getByLabel("Name").fill(shelf);
  await dialog.getByRole("button", { name: "Shelf", exact: true }).click();
  await dialog.getByRole("button", { name: "Add place" }).click();

  await page.getByRole("link", { name: `Code for ${shelf}` }).click();

  await expect(page.getByRole("heading", { level: 1, name: shelf })).toBeVisible();
  await expect(page).toHaveURL(/\/filament\/places\/[A-HJKMNP-Z2-9]{3}#place-code$/);
  const print = page.getByRole("link", { name: "Print place code" });
  await expect(print).toBeFocused();
  const preview = page.getByRole("img", { name: `Place code for ${shelf}` });
  await expect.poll(() => preview.evaluate((image: HTMLImageElement) => image.naturalWidth)).toBe(320);
  const pdf = await page.request.get((await print.getAttribute("href")) ?? "");
  expect(pdf.status()).toBe(200);
  expect(pdf.headers()["content-type"]).toBe("application/pdf");
});

// An NFC tag is typed on the spool's page (#123 step 5.5.6); while one spool has it, no other can.
test("a person adds an NFC tag to a spool, is refused it on another, and removes it", async ({ page }) => {
  await signIn(page);
  const tag = `04:E2:E${Date.now() % 100000}`;
  const spools: string[] = [];
  for (const _ of [1, 2]) {
    await addSpoolOfFirstColor(page);
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await expect(page).toHaveURL(/\/filament\/spools\/[A-HJKMNP-Z2-9]{5}$/);
    spools.push(page.url());
  }
  const [first, second] = [
    required(spools[0], "the first spool's page"),
    required(spools[1], "the second spool's page"),
  ];
  const addTag = async () => {
    await page.getByRole("region", { name: "Tags" }).getByRole("button", { name: "Add a tag" }).click();
    const dialog = page.getByRole("dialog", { name: "Add a tag" });
    await dialog.getByRole("textbox", { name: "NFC tag ID" }).fill(tag);
    await dialog.getByRole("button", { name: "Add tag" }).click();
    return dialog;
  };

  await page.goto(first);
  await expect(await addTag()).toBeHidden();
  const tags = page.getByRole("region", { name: "Tags" });
  await expect(tags.getByText(tag, { exact: true })).toBeVisible();

  await page.goto(second);
  const refused = await addTag();
  await expect(refused.getByText("That NFC tag is already on another spool.")).toBeVisible();
  await refused.getByRole("button", { name: "Cancel" }).click();

  await page.goto(first);
  await tags.getByRole("button", { name: `Remove NFC tag ${tag}` }).click();
  await expect(tags.getByText(tag, { exact: true })).toBeHidden();
});

// Drying is recorded, not inferred (#123 step 5.6): a run in a dryer shows on the spool and the dryer.
test("a person records drying for a spool in a dryer, corrects it, and sees it on the dryer", async ({ page }) => {
  await signIn(page);
  const dryer = `E2E drying dryer ${Date.now()}`;
  await page.goto("/filament/places");
  await page.getByRole("button", { name: "Add a place" }).click();
  const add = page.getByRole("dialog", { name: "Add a place" });
  await add.getByLabel("Name").fill(dryer);
  await add.getByRole("button", { name: "Dryer", exact: true }).click();
  await add.getByRole("button", { name: "Add place" }).click();
  await expect(page.getByRole("region", { name: dryer })).toBeVisible();

  await addSpoolOfFirstColor(page);
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page).toHaveURL(/\/filament\/spools\/[A-HJKMNP-Z2-9]{5}$/);
  const code = page.url().slice(-5);
  await page.goto("/filament/places");
  const card = page.getByRole("region", { name: dryer });
  await card.getByRole("button", { name: `Add a spool to ${dryer}` }).click();
  const search = page.getByRole("dialog", { name: `Add a spool to ${dryer}` });
  await search.getByRole("searchbox", { name: "Find a spool" }).fill(code);
  await search.getByRole("button", { name: `· ${code}` }).click();
  await page.getByRole("button", { name: "Move here" }).click();
  await expect(card.getByRole("link", { name: `· ${code}` })).toBeVisible();
  await page.goto("/filament/spools?in=dryers");
  await page.getByRole("combobox", { name: "Place" }).selectOption({ label: dryer });
  await page.getByRole("listitem").filter({ hasText: code }).getByRole("link").first().click();
  await expect(page.getByRole("region", { name: "Where it is" }).getByText(dryer, { exact: true })).toBeVisible();

  const drying = page.getByRole("region", { name: "Drying" });
  await drying.getByRole("button", { name: "Record drying" }).click();
  const record = page.getByRole("dialog", { name: "Record drying" });
  // The dryer the spool is in is already chosen.
  const where = record.getByRole("combobox", { name: "Where" });
  const dryerChoice = await where.getByRole("option", { name: dryer, exact: true }).getAttribute("value");
  await expect(where).toHaveValue(required(dryerChoice ?? undefined, "the dryer among the places to dry in"));
  await record.getByRole("textbox", { name: "Temperature" }).fill("55");
  await record.getByRole("textbox", { name: "Time" }).fill("6");
  await record.getByRole("button", { name: "Save drying" }).click();
  await expect(record).toBeHidden();
  await expect(drying.getByText(`· ${dryer}`)).toBeVisible();
  await expect(drying.getByText("55 °C · 6 h")).toBeVisible();
  await expect(page.getByRole("region", { name: "Purchase details" }).getByText("Last dried")).toBeVisible();

  await drying.getByRole("button", { name: /^Edit drying of / }).click();
  const edit = page.getByRole("dialog", { name: "Edit drying" });
  await edit.getByRole("textbox", { name: "Time" }).fill("8");
  await edit.getByRole("button", { name: "Save" }).click();
  await expect(edit).toBeHidden();
  await expect(drying.getByText("55 °C · 8 h")).toBeVisible();

  await page.goto("/filament/places");
  await expect(page.getByRole("region", { name: dryer }).getByText(/· last dried \w{3} \d+$/)).toBeVisible();
});

// The saved review models a tab opened before the printer went away. Its write
// reaches the real Filament owner, which must not treat that review as current.
test("a saved RFID review cannot add a spool after the printer is gone", async ({ page }) => {
  await signIn(page);
  const tag = Date.now().toString(16).toUpperCase().padStart(32, "0");
  const reported = {
    tag_kind: "bambu_rfid",
    tag,
    brand: "Bambu Lab",
    product: "PLA Basic",
    material: "PLA",
    color: "#00AE42",
    remaining: "80",
  };
  const slot = new URLSearchParams({
    printer: "00000000-0000-4000-8000-0000000000e2",
    slot: "3",
    unit_id: "0",
    unit: "AMS 1",
    ...reported,
  });
  const current = await page.request.get("/api/filament/printer-slot", { params: Object.fromEntries(slot) });
  expect(await current.json()).toMatchObject({ color: null, place: null, placement_review: null });
  const lookup = await page.request.get("/api/filament/printer-slot", { params: reported });
  const preview = await lookup.json();
  const proof = "195b4898-fb2b-48d9-8f9c-ad98dbbec2a7";
  await page.route("**/api/filament/printer-slot?*", (route) =>
    route.fulfill({ json: { ...preview, placement_review: proof } }),
  );
  const untagged = page.waitForResponse("**/api/filament/spools/untagged");
  await page.goto(`/filament/spools/new?${slot}`);

  await expect(page.getByText(/^Bambu Lab PLA Basic in .+, read from AMS 1 › Slot 3\./)).toBeVisible();
  // Other scenarios may have added a spool of the slot's color without a tag, which it asks about.
  const spools = (await (await untagged).json()).spools as { color_id: string }[];
  const color = preview.color?.color_id;
  if (spools.some((spool) => spool.color_id === color)) {
    const which = page.getByRole("dialog", { name: "Which of your spools is this?" });
    await which.getByRole("button", { name: "Add as a new spool" }).click();
  }
  await expect(page.getByRole("textbox", { name: "RFID tag" })).toHaveValue(tag);
  await expect(page.getByRole("textbox", { name: "Remaining now" })).toHaveValue("800 g");
  const writing = page.waitForResponse(
    (response) => response.url().endsWith("/api/filament/spools") && response.request().method() === "POST",
  );
  await page.getByRole("button", { name: "Save", exact: true }).click();
  const refused = await writing;
  expect(refused.request().headers()["x-filament-placement-review"]).toBe(proof);
  expect(refused.status()).toBe(409);
  expect(await refused.json()).toMatchObject({ code: "stale_placement_review" });
  const found = await page.request.get("/api/filament/printer-slot", { params: { tag_kind: "bambu_rfid", tag } });
  expect((await found.json()).spool).toBeNull();
  await page.unroute("**/api/filament/printer-slot?*");

  await addSpoolOfFirstColor(page);
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page).toHaveURL(/\/filament\/spools\/[A-HJKMNP-Z2-9]{5}$/);
  const tags = page.getByRole("region", { name: "Tags" });
  await expect(tags.getByText("None yet")).toBeVisible();
  await tags.getByRole("button", { name: "Link from slot…" }).click();
  const dialog = page.getByRole("dialog", { name: "Link an RFID tag" });
  await expect(dialog.getByText(/^Not listed\? Load the spool in an AMS/)).toBeVisible();
  await expect(dialog.getByRole("listitem")).toHaveCount(0);
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toBeHidden();
});

// While a link is on its way, Link an RFID tag stays open, even on Escape; once the service has
// answered, Escape closes it (#12). The sandbox has no printer, so the list of slots is the one a
// printer would give, and the service refuses the link because none reads that tag.
test("Link an RFID tag stays open while a link is on its way", async ({ page }) => {
  await signIn(page);
  await addSpoolOfFirstColor(page);
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page).toHaveURL(/\/filament\/spools\/[A-HJKMNP-Z2-9]{5}$/);
  const proof = "64dbae62-8cbd-48d9-84fb-4dc40b45cb41";
  await page.route("**/api/filament/rfid-tags/unlinked", (route) =>
    route.fulfill({
      json: {
        slots: [
          {
            printer: "00000000-0000-4000-8000-0000000000e2",
            unit_id: 0,
            slot: 3,
            holder: null,
            kind: "bambu_rfid",
            value: Date.now().toString(16).toUpperCase().padStart(32, "0"),
            place: "H2D A",
            position: 3,
            filament: "Orange PLA Basic",
            brand: "Bambu Lab",
            placement_review: proof,
          },
        ],
      },
    }),
  );
  let release = () => {};
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route(/\/api\/filament\/spools\/[A-HJKMNP-Z2-9]{5}\/rfid-tag$/, async (route) => {
    await held;
    await route.continue();
  });

  await page.getByRole("region", { name: "Tags" }).getByRole("button", { name: "Link from slot…" }).click();
  const dialog = page.getByRole("dialog", { name: "Link an RFID tag" });
  await dialog.getByRole("button", { name: "Link H2D A · Position 3" }).click();
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeVisible();

  const refused = page.waitForResponse(
    (response) => response.url().endsWith("/rfid-tag") && response.request().method() === "POST",
  );
  release();
  const response = await refused;
  expect(response.request().headers()["x-filament-placement-review"]).toBe(proof);
  expect(response.status()).toBe(409);
  expect(await response.json()).toMatchObject({ code: "stale_placement_review" });
  await expect(dialog.getByRole("alert")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
});

type Box = { left: number; right: number; top: number; bottom: number };

/** How many columns the boxes stand in, by their left edges. */
const columnsOf = (boxes: Box[]) => new Set(boxes.map((box) => Math.round(box.left))).size;

/** The space above a box: to the box above it in its column, or to the top of the list. */
function gapAbove(box: Box, boxes: Box[], top: number) {
  const column = boxes.filter((other) => Math.round(other.left) === Math.round(box.left));
  const above = column.filter((other) => other.bottom <= box.top).map((other) => other.bottom);
  return box.top - Math.max(top, ...above);
}

const widestGapAbove = (boxes: Box[]) => {
  const top = Math.min(...boxes.map((box) => box.top));
  return Math.max(...boxes.map((box) => gapAbove(box, boxes, top)));
};

/** Two boxes overlap when they share more than a pixel both across and down. */
const overlaps = (a: Box, b: Box) =>
  a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1;

const anyOverlap = (boxes: Box[]) => boxes.some((a, i) => boxes.slice(i + 1).some((b) => overlaps(a, b)));

/** Imports invented spools from `rows` of a Filament Profiles export, through the page's own session. */
async function importRows(page: Page, rows: string[]) {
  const file = [
    "short_code,brand,material,material_type,color,location,remaining_grams,empty_spool_weight,spool_spool_type",
    ...rows,
  ].join("\n");
  const status = await page.evaluate(
    async (body) => {
      const answer = await fetch("/api/filament/import", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      return answer.status;
    },
    { source: "filament_profiles", file: `${file}\n`, currency: "USD", refills: [] },
  );
  expect(status).toBe(201);
}

// My spools packs filament cards into as many columns as the list's width allows, each card under
// the shortest column, so a long card leaves no gap beside the short ones.
test("filament cards pack into the columns the list's width allows", async ({ page }) => {
  await signIn(page);
  const tag = `Masonry${Date.now()}`;
  const filaments = [
    ["ABS", "Basic", 6],
    ["ASA", "Basic", 1],
    ["PC", "FR", 1],
    ["PETG", "HF", 1],
    ["PLA", "Matte", 2],
  ] as const;
  const rows = filaments.flatMap(([material, type, count]) =>
    Array.from(
      { length: count },
      (_, n) => `${tag}-${material}-${n},Bambu Lab,${material},${type},${tag} ${n + 1},,800,200,Plastic`,
    ),
  );
  await page.goto("/filament/spools");
  await importRows(page, rows);
  await page.reload();
  await page.getByRole("searchbox", { name: "Find a spool" }).fill(tag);
  await expect(page.getByRole("region", { name: /^Bambu Lab / })).toHaveCount(filaments.length);

  const cards = page.getByRole("region", { name: /^Bambu Lab / });
  const layout = async () => {
    const boxes = await cards.evaluateAll((sections) =>
      sections.map((section) => {
        const { left, right, top, bottom } = section.getBoundingClientRect();
        return { left, right, top, bottom };
      }),
    );
    return { columns: columnsOf(boxes), widestGap: widestGapAbove(boxes), overlap: anyOverlap(boxes) };
  };

  for (const [width, columns] of [
    [1900, 4],
    [1600, 3],
    [1280, 2],
    [600, 1],
  ] as const) {
    await page.setViewportSize({ width, height: 1000 });
    await expect(async () => {
      const now = await layout();
      expect(now.columns).toBe(columns);
      expect(now.overlap).toBe(false);
      // The list's 20px gap and no more: a short card never waits under a long one's row.
      expect(now.widestGap).toBeLessThanOrEqual(21);
    }).toPass();
  }
});

// The change stream (ADR 0020): a spool added in another tab shows on My spools without a reload,
// through the proxy and its sign-in check.
test("a spool added in another tab shows on my spools without a reload", async ({ page, context }) => {
  await signIn(page);
  const stream = page.waitForResponse("**/api/filament/events");
  await page.goto("/filament/spools");
  expect((await stream).headers()["content-type"]).toBe("text/event-stream");

  const tag = `Stream${Date.now()}`;
  const other = await context.newPage();
  await other.goto("/filament/spools");
  await importRows(other, [`${tag}-1,Bambu Lab,PLA,Matte,${tag} 1,,800,200,Plastic`]);

  await expect(page.getByRole("link", { name: `${tag} 1` })).toBeVisible();
});

// Add from invoice (#361): the browser sends the file itself, through the proxy, and the filament
// service reads it into a review without storing a spool. The order email is invented.
test("an order email dropped on Add from invoice comes back as a review, and nothing is stored", async ({ page }) => {
  await signIn(page);
  const counts = async () => (await (await page.request.get("/api/filament/spools")).json()).counts;
  const before = await counts();
  const email = await readFile(
    new URL("../crates/filament/tests/fixtures/invoices/bambu-us-order.eml", import.meta.url),
  );
  await page.goto("/filament/spools");
  await page.getByRole("link", { name: "Add a spool", exact: true }).click();
  await page.getByRole("link", { name: /^Add from invoice/ }).click();
  await page.getByLabel("Choose file").setInputFiles({ name: "order.eml", mimeType: "message/rfc822", buffer: email });

  await expect(page.getByRole("heading", { level: 1, name: "Review purchase" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Bambu Lab parser · No AI · order.eml" })).toBeVisible();
  const order = page.getByRole("region", { name: "Order details" });
  await expect(order.getByText("us000000000000000001")).toBeVisible();
  await expect(page.getByRole("article")).toHaveCount(4);
  expect(await counts()).toEqual(before);
});

// A photo no parser reads goes, through the proxy, to prism3d's reader (#361, ADR 0027). With no
// connected provider the page offers the provider settings, not an empty model picker.
test("a photo without a provider links to the provider card in General", async ({ page }) => {
  await signIn(page);
  await page.goto("/filament/invoice");
  await expect(page.getByText("No model chosen for reading invoices yet.")).toBeVisible();
  const photo = Buffer.from("\x89PNG\r\n\x1a\n an invented receipt", "binary");
  await page.getByLabel("Choose file").setInputFiles({ name: "receipt.png", mimeType: "image/png", buffer: photo });

  await expect(page.getByRole("heading", { level: 1, name: "A provider is needed" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "No file sent to AI" })).toBeVisible();
  await page.getByRole("link", { name: "Connect a provider" }).press("Enter");
  await expect(page).toHaveURL("/settings#ai-providers");
  await expect(page.getByRole("region", { name: "AI providers" })).toBeInViewport();
});

// On order (#361): each row opens its spool, and nothing else on the page does. Two spools are added
// on order through the import, with an invented order and filaments to be chosen.
test("on order, a row opens its spool and the rest of the page still works", async ({ page }) => {
  await signIn(page);
  const tag = `e2e-order-${Date.now()}`;
  const spool = { candidates: [] };
  const purchase = {
    order: { seller: "Invented Store", order_number: tag, bought_on: "2026-12-01", currency: "USD" },
    lines: [{ name: `${tag} PLA`, total: 40, net_grams: 1000, spools: [spool, spool] }],
    on_order: true,
  };
  const added = await page.request.post("/api/filament/invoices/import", { data: purchase });
  expect(added.status()).toBe(201);
  const [first] = ((await added.json()).spools as { code: string }[]).map((one) => one.code);

  await page.goto(`/filament/spools?ordered=true&q=${tag}`);
  const list = page.getByRole("region", { name: "On order" });
  await expect(list.getByRole("listitem")).toHaveCount(2);
  await list.getByRole("link", { name: `Receive ${first}` }).click();
  await expect(page).toHaveURL(`/filament/receive?spools=${first}`);
  await expect(page.getByRole("radio", { name: "Holding" })).toBeChecked();
  await page.getByRole("button", { name: "Continue" }).click();
  await page.getByRole("button", { name: "Without labels" }).click();
  await expect(page.getByRole("region", { name: `${first} is now in stock` }).getByText("Holding")).toBeVisible();
  const showingPlaces = page.waitForResponse(
    (response) => response.url().endsWith("/api/filament/places") && response.request().method() === "GET",
  );
  await page.goto("/filament/places");
  const places = await showingPlaces;
  expect(places.status()).toBe(200);
  expect((await places.json()).not_placed).toContainEqual(expect.objectContaining({ code: first }));
  const holding = page.getByRole("region", { name: "Holding" });
  await expect(holding.locator(`a[href="/filament/spools/${first}"]`)).toBeVisible();

  await page.goto(`/filament/spools?ordered=true&q=${tag}`);
  await expect(page.getByRole("region", { name: "On order" }).getByRole("listitem")).toHaveCount(1);
  await page.getByRole("navigation", { name: "Filament" }).getByRole("link", { name: "Catalog" }).click();
  await expect(page).toHaveURL(/\/filament\/catalog/);
});

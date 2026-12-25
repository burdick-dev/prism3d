import { expect, type Page } from "@playwright/test";
import { openCatalogSpoolForm, saveCatalogSpool } from "./filament-inventory";
import { bambuOrderEmail } from "./invoice-files";
import { expectLabelDownload, expectLabelPreview, expectPrintPdf } from "./label-files";
import { filament, ownerRows } from "./owner-database";
import { test } from "./owner-session";
import { required } from "./required";
import { remainingWeight } from "./spool-reading";

const api = "/api/filament";
const spools = `${api}/spools`;
const catalog = `${api}/catalog`;

function fields(answer: unknown): Record<string, unknown> {
  if (typeof answer !== "object" || answer === null || Array.isArray(answer)) {
    throw new Error("Expected a JSON object from Filament");
  }
  return { ...answer };
}

function rows(answer: unknown): readonly unknown[] {
  if (!Array.isArray(answer)) throw new Error("Expected a JSON list from Filament");
  return answer;
}

function id(value: unknown): string {
  if (typeof value !== "string" || !value) throw new Error("Expected a record identifier from Filament");
  return value;
}

async function read(page: Page, path: string) {
  const answer = await page.request.get(path);
  await expect(answer).toBeOK();
  return fields(await answer.json());
}

async function stockCounts(page: Page) {
  const counts = fields((await read(page, spools))["counts"]);
  const { spools: total, drying } = counts;
  if (typeof total !== "number" || typeof drying !== "number") throw new Error("Missing inventory counts");
  return { total, drying };
}

async function createCatalogSpool(page: Page) {
  await openCatalogSpoolForm(page);
  return saveCatalogSpool(page);
}

async function addPlace(page: Page, name: string, kind: "Shelf" | "Dryer") {
  await page.getByRole("button", { name: "Add a place" }).click();
  const dialog = page.getByRole("dialog", { name: "Add a place" });
  await dialog.getByLabel("Name").fill(name);
  await dialog.getByRole("button", { name: kind, exact: true }).click();
  await dialog.getByRole("button", { name: "Add place" }).click();
  const place = page.getByRole("region", { name, exact: true });
  await expect(place).toBeVisible();
  return place;
}

test("the installed catalog credits the Open Filament Database and serves a filament's colors", async ({ page }) => {
  const overview = await read(page, catalog);
  expect(overview["filament_count"]).toBeGreaterThan(1000);
  expect(overview["brand_count"]).toBeGreaterThan(100);
  expect(rows(overview["materials"])[0]).toMatchObject({ name: "PLA" });
  expect(overview["attribution"]).toEqual(expect.any(String));
  await page.goto("/filament/catalog");
  const source = "https://openfilamentdatabase.org";
  const credit = page.getByRole("link", { name: source, exact: true });
  await expect(credit).toBeVisible();
  const href = required((await credit.getAttribute("href")) ?? undefined, "the catalog source URL");
  expect(new URL(href).origin).toBe(source);

  const query = new URLSearchParams({ q: "bambu basic", material: "PLA", limit: "5" });
  const results = await read(page, `${catalog}/filaments?${query}`);
  expect(results["attribution"]).toBe(overview["attribution"]);
  expect(results["total"]).toBeGreaterThan(0);
  const card = fields(rows(results["filaments"])[0]);
  expect(card).toMatchObject({ brand: "Bambu Lab", material: "PLA" });

  const detail = await read(page, `${catalog}/filaments/${encodeURIComponent(id(card["id"]))}`);
  expect(detail["attribution"]).toBe(overview["attribution"]);
  const filament = fields(detail["filament"]);
  expect(filament["id"]).toBe(card["id"]);
  expect(rows(filament["colors"])).toHaveLength(Number(card["color_count"]));
  expect((await page.request.get(`${catalog}/filaments/no-such-filament`)).status()).toBe(404);
});

test("a spool saved from the catalog is in Holding and reopens from stock and its color", async ({ page }) => {
  const { color, colorPage } = await openCatalogSpoolForm(page);
  const lot = "Catalog purchase lot";
  await expect(page.getByRole("heading", { level: 1, name: "Add a spool" })).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Place" })).toHaveValue("Holding");
  await page.getByRole("textbox", { name: "Purchased from" }).fill("Bambu Lab");
  await page.getByRole("textbox", { name: "Lot" }).fill(lot);
  const code = await saveCatalogSpool(page);
  await expect(page.getByRole("heading", { level: 1, name: color, exact: true })).toBeVisible();
  await expect(page.getByRole("region", { name: "Purchase details" }).getByText(lot, { exact: true })).toBeVisible();
  await expect(page.getByRole("region", { name: "Where it is" }).getByText("Holding", { exact: true })).toBeVisible();
  expect(await read(page, `${spools}/${code}`)).toMatchObject({ code, lot, seller: "Bambu Lab", place: null });
  // The packaged SQLite catalog is present on both engines. Match the new purchase in writable inventory.
  expect(ownerRows(filament, () => "select code, lot, seller, place_id from spools where lot is not null")).toEqual(
    expect.arrayContaining([{ code, lot, seller: "Bambu Lab", place_id: null }]),
  );
  console.log(`Verified Host and Filament inventory on ${process.env["PRISM3D_E2E_ENGINE"]}`);

  await page.getByRole("link", { name: "← My spools" }).click();
  await page.getByRole("searchbox", { name: "Find a spool" }).fill(code.toLowerCase());
  const stock = page.getByRole("main").getByRole("listitem");
  await expect(stock).toHaveCount(1);
  const spoolLink = page.getByRole("link", { name: color, exact: true });
  await expect(spoolLink).toHaveAttribute("href", `/filament/spools/${code}`);
  await expect(stock.filter({ has: spoolLink }).getByText("Holding", { exact: true })).toBeVisible();

  await page.goto(colorPage);
  const yours = page.getByRole("region", { name: "Your spools of this color" });
  const ownRow = yours.getByRole("listitem").filter({ has: page.locator(`a[href="/filament/spools/${code}"]`) });
  await expect(ownRow.getByText(`· ${code}`, { exact: true })).toBeVisible();
});

// The owner integration tests scan the QR pixels. This checks the actual browser files and
// follows the same short-link contract to the saved spool.
test("spool and catalog labels draw as PNGs and the spool label downloads as PNG and PDF", async ({ page }, info) => {
  const { colorPage } = await openCatalogSpoolForm(page);
  const code = await saveCatalogSpool(page);
  const spool = page.url();
  const card = page.getByRole("region", { name: "Library label" });
  await expectLabelPreview(card.getByRole("img", { name: "Library label preview" }));
  const download = card.getByRole("link", { name: "Download" });
  const filename = `spool-${code.toLowerCase()}-label`;
  await expectLabelDownload(download, `${filename}.png`, "image/png");
  await card.getByRole("combobox", { name: "File type" }).selectOption({ label: "PDF" });
  await expectLabelDownload(download, `${filename}.pdf`, "application/pdf");
  await page.evaluate(() => document.fonts.ready);
  await card.screenshot({ path: info.outputPath("library-label.png") });

  await page.goto(colorPage);
  await expectLabelPreview(page.getByRole("img", { name: "Catalog label preview" }));
  await page.goto(`/filament/s/${code}`);
  await expect(page).toHaveURL(spool);
});

test("a shelf's code link focuses its print action and serves the shelf's PNG and PDF", async ({ page }) => {
  const shelf = "E2E code shelf";
  await page.goto("/filament/places");
  const card = await addPlace(page, shelf, "Shelf");
  await card.getByRole("link", { name: `Code for ${shelf}` }).click();
  await expect(page.getByRole("heading", { level: 1, name: shelf })).toBeVisible();
  await expect(page).toHaveURL(/\/filament\/places\/[A-HJKMNP-Z2-9]{3}#place-code$/);
  const print = page.getByRole("link", { name: "Print place code" });
  await expect(print).toBeFocused();
  await expectLabelPreview(page.getByRole("img", { name: `Place code for ${shelf}` }));
  await expectPrintPdf(print, "place-e2e-code-shelf-label.pdf");
});

test("a weighed spool can leave stock, be removed and restored, then return with the new weight", async ({ page }) => {
  const code = await createCatalogSpool(page);
  const weigh = page.getByRole("form", { name: "Update weight" });
  // The catalog's first color has no empty-spool weight, so enter only what's left.
  await weigh.getByLabel(/what is left/i).fill("640");
  await weigh.getByRole("button", { name: "Save" }).click();
  const left = remainingWeight(page.getByRole("region", { name: "Weight" }));
  await expect(left).toHaveAttribute("value", "640");
  expect(await read(page, `${spools}/${code}`)).toMatchObject({ remaining_grams: 640 });

  await page.getByRole("region", { name: "Purchase details" }).getByRole("button", { name: "Edit" }).click();
  await page.getByRole("dialog").getByText("Finished with it").click();
  await page.getByRole("dialog").getByRole("button", { name: "Mark as used up" }).click();
  const usedUp = page.getByRole("region", { name: "Used up", exact: true });
  await expect(usedUp).toBeVisible();
  await page.getByRole("link", { name: "← My spools" }).click();
  await page.getByRole("button", { name: /^Used up · \d+$/ }).click();
  const usedUpRow = usedUp.getByRole("link").and(page.locator(`a[href="/filament/spools/${code}"]`));
  await expect(usedUpRow).toBeVisible();
  await page.getByRole("button", { name: /^Spools · \d+$/ }).click();
  await expect(page).toHaveURL("/filament/spools");
  await page.getByRole("button", { name: /^Used up · \d+$/ }).click();
  await usedUpRow.click();

  await usedUp.getByRole("button", { name: "Remove" }).click();
  const removed = page.getByRole("region", { name: "Removed" });
  await expect(removed).toBeVisible();
  const listing = async () => rows((await read(page, `${spools}/used-up`))["spools"]);
  const saved = expect.objectContaining({ code, remaining_grams: 0 });
  expect(await listing()).not.toEqual(expect.arrayContaining([expect.objectContaining({ code })]));
  await page.reload();
  await removed.getByRole("button", { name: "Restore" }).click();
  await expect(usedUp).toBeVisible();
  expect(await listing()).toEqual(expect.arrayContaining([saved]));

  await page.getByRole("button", { name: "Not used up after all" }).click();
  await page.getByRole("form", { name: "Not used up after all" }).getByLabel("Or set what is left").fill("200");
  await page.getByRole("button", { name: "Put back" }).click();
  await expect(page.getByRole("button", { name: "Update weight" })).toBeVisible();
  await page.reload();
  await expect(left).toHaveAttribute("value", "200");
  await expect(page.getByRole("region", { name: "History" })).toHaveCount(0);
});

test("a spool moves between a shelf, a dryer and Holding, and returns to its saved home", async ({ page }) => {
  const shelf = "E2E move shelf";
  const dryer = "E2E move dryer";
  await page.goto("/filament/places");
  await addPlace(page, shelf, "Shelf");
  await addPlace(page, dryer, "Dryer");
  const before = await stockCounts(page);
  const code = await createCatalogSpool(page);

  const where = page.getByRole("region", { name: "Where it is" });
  const destinations = [
    { name: shelf, choice: `${shelf} Shelf`, drying: before.drying },
    { name: dryer, choice: `${dryer} Dryer`, drying: before.drying + 1 },
    { name: "Holding", choice: "Holding", drying: before.drying },
  ];
  for (const { name, choice, drying } of destinations) {
    await where.getByRole("button", { name: "Move" }).click();
    const move = page.getByRole("dialog", { name: /^Move spool / });
    await move.getByRole("radio", { name: choice, exact: true }).check();
    await move.getByRole("button", { name: "Move", exact: true }).click();
    await expect(move).toBeHidden();
    await expect(where.getByText(name, { exact: true })).toBeVisible();
    expect(await stockCounts(page)).toEqual({ total: before.total + 1, drying });
  }
  await page.reload();
  await expect(where.getByText("Holding", { exact: true })).toBeVisible();
  await where.getByRole("button", { name: "Return to its home" }).click();
  await expect(where.getByText(shelf, { exact: true })).toBeVisible();
  await page.goto("/filament/places");
  await expect(page.getByRole("region", { name: shelf }).getByRole("link", { name: `· ${code}` })).toBeVisible();
  expect(await stockCounts(page)).toEqual({ total: before.total + 1, drying: before.drying });
});

test("a duplicate NFC tag is refused until the first spool releases it", async ({ page }) => {
  const tag = "04:E2:E5:60:00:01";
  const first = await createCatalogSpool(page);
  const second = await createCatalogSpool(page);
  const tags = page.getByRole("region", { name: "Tags" });
  const dialog = page.getByRole("dialog", { name: "Add a tag" });
  const addTag = async (code: string) => {
    await page.goto(`/filament/spools/${code}`);
    await tags.getByRole("button", { name: "Add a tag" }).click();
    await dialog.getByRole("textbox", { name: "NFC tag ID" }).fill(tag);
    const response = page.waitForResponse(`**${spools}/${code}/tags`);
    await dialog.getByRole("button", { name: "Add tag" }).click();
    return response;
  };

  expect((await addTag(first)).status()).toBe(200);
  await expect(dialog).toBeHidden();
  await expect(tags.getByText(tag, { exact: true })).toBeVisible();

  // The private API exposes a 409 without a domain code for duplicate NFC.
  expect((await addTag(second)).status()).toBe(409);
  await expect(dialog.getByRole("alert")).toBeVisible();
  expect((await read(page, `${spools}/${second}`))["tags"]).toEqual([]);
  await dialog.getByRole("button", { name: "Cancel" }).click();

  await page.goto(`/filament/spools/${first}`);
  await tags.getByRole("button", { name: `Remove NFC tag ${tag}` }).click();
  await expect(tags.getByText(tag, { exact: true })).toBeHidden();
  expect((await read(page, `${spools}/${first}`))["tags"]).toEqual([]);
  expect((await addTag(second)).status()).toBe(200);
  await expect(dialog).toBeHidden();
  await page.reload();
  await expect(tags.getByText(tag, { exact: true })).toBeVisible();
});

test("a drying record defaults to the spool's dryer and its correction persists in history", async ({ page }) => {
  const dryer = "E2E record dryer";
  await page.goto("/filament/places");
  const card = await addPlace(page, dryer, "Dryer");
  const code = await createCatalogSpool(page);
  await page.goto("/filament/places");
  await card.getByRole("button", { name: `Add a spool to ${dryer}` }).click();
  const search = page.getByRole("dialog", { name: `Add a spool to ${dryer}` });
  await search.getByRole("searchbox", { name: "Find a spool" }).fill(code);
  await search.getByRole("button", { name: `· ${code}` }).click();
  await page.getByRole("button", { name: "Move here" }).click();
  await expect(card.getByRole("link", { name: `· ${code}` })).toBeVisible();
  await page.goto("/filament/spools?in=dryers");
  await page.getByRole("combobox", { name: "Place" }).selectOption({ label: dryer });
  await page
    .getByRole("link")
    .and(page.locator(`a[href="/filament/spools/${code}"]`))
    .click();
  await expect(page.getByRole("region", { name: "Where it is" }).getByText(dryer, { exact: true })).toBeVisible();

  const drying = page.getByRole("region", { name: "Drying" });
  await drying.getByRole("button", { name: "Record drying" }).click();
  const record = page.getByRole("dialog", { name: "Record drying" });
  const where = record.getByRole("combobox", { name: "Where" });
  const option = where.getByRole("option", { name: dryer, exact: true });
  const dryerChoice = required((await option.getAttribute("value")) ?? undefined, "the dryer in the place picker");
  await expect(where).toHaveValue(dryerChoice);
  await record.getByRole("textbox", { name: "Temperature" }).fill("55");
  await record.getByRole("textbox", { name: "Time" }).fill("6");
  await record.getByRole("button", { name: "Save drying" }).click();
  await expect(record).toBeHidden();
  const [original] = rows((await read(page, `${spools}/${code}`))["drying"]);
  expect(original).toMatchObject({ place: { code: dryerChoice, name: dryer }, temperature_celsius: 55, hours: 6 });
  await expect(
    page.getByRole("region", { name: "Purchase details" }).getByText("Last dried", { exact: true }),
  ).toBeVisible();

  await drying.getByRole("button", { name: /^Edit drying of / }).click();
  const edit = page.getByRole("dialog", { name: "Edit drying" });
  await edit.getByRole("textbox", { name: "Time" }).fill("8");
  await edit.getByRole("button", { name: "Save" }).click();
  await expect(edit).toBeHidden();
  await page.reload();
  await expect(drying.getByRole("listitem")).toHaveCount(1);
  const runs = rows((await read(page, `${spools}/${code}`))["drying"]);
  expect(runs).toMatchObject([
    {
      id: id(fields(original)["id"]),
      place: { name: dryer, code: dryerChoice },
      temperature_celsius: 55,
      hours: 8,
      started_at: expect.any(String),
    },
  ]);
  const places = await read(page, `${api}/places`);
  expect(places["places"]).toEqual(
    expect.arrayContaining([
      expect.objectContaining({
        name: dryer,
        code: dryerChoice,
        last_dried: fields(runs[0])["started_at"],
      }),
    ]),
  );
});

test("a reloaded inventory counts a second tab's live import exactly once", async ({ page, context }) => {
  const before = await stockCounts(page);
  const loaded = page
    .getByRole("searchbox", { name: "Find a spool" })
    .or(page.getByRole("region", { name: "Start your filament inventory" }));
  await page.goto("/filament/spools");
  await expect(loaded).toBeVisible();
  const [connected] = await Promise.all([page.waitForResponse(`**${api}/events`), page.reload()]);
  expect(connected.status()).toBe(200);
  expect(connected.headers()["content-type"]).toBe("text/event-stream");
  const color = "Stream sample";
  const link = page.getByRole("link", { name: color, exact: true });
  await expect(loaded).toBeVisible();
  await expect(link).toHaveCount(0);
  const other = await context.newPage();
  try {
    await other.goto("/filament/spools");
    const file = [
      "short_code,brand,material,material_type,color,location,remaining_grams,empty_spool_weight,spool_spool_type",
      `STREAM-1,Bambu Lab,PLA,Matte,${color},,800,200,Plastic`,
      "",
    ].join("\n");
    const status = await other.evaluate(
      async (data) => {
        const result = await fetch("/api/filament/import", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(data),
        });
        return result.status;
      },
      { source: "filament_profiles", file, currency: "USD", refills: [] },
    );
    expect(status).toBe(201);
    await expect(link).toBeVisible();
    const total = page.getByRole("button", { name: `Spools · ${before.total + 1}`, exact: true });
    await expect(total).toBeVisible();
    await page.reload();
    await expect(link).toBeVisible();
    await expect(total).toBeVisible();
    expect(await stockCounts(page)).toEqual({ total: before.total + 1, drying: before.drying });
  } finally {
    await other.close();
  }
});

test("the real order-email parser opens a review without saving stock", async ({ page }) => {
  const counts = async () => fields((await read(page, spools))["counts"]);
  const before = await counts();
  const email = await bambuOrderEmail();
  await page.goto("/filament/spools");
  await page.getByRole("link", { name: "Add a spool", exact: true }).click();
  await page.getByRole("link", { name: /^Add from invoice/ }).click();
  const [answer] = await Promise.all([
    page.waitForResponse(`**${api}/invoices/review`),
    page.getByLabel("Choose file").setInputFiles(email),
  ]);
  expect(answer.status()).toBe(200);
  expect(answer.request().headers()["content-type"]).toBe("application/octet-stream");
  const orderNumber = "us000000000000000001";
  expect(await answer.json()).toMatchObject({
    order: { seller: "Bambu Lab", order_number: orderNumber, bought_on: "2026-12-13", currency: "USD" },
    spools: 6,
    repeat: null,
  });

  await expect(page.getByRole("heading", { level: 1, name: "Review purchase" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Bambu Lab parser · No AI · order.eml" })).toBeVisible();
  await expect(
    page.getByRole("region", { name: "Order details" }).getByText(orderNumber, { exact: true }),
  ).toBeVisible();
  await expect(page.getByRole("article")).toHaveCount(4);
  expect(await counts()).toEqual(before);
});

test("receiving one of two ordered spools puts only that spool in Holding", async ({ page }) => {
  const orderNumber = "e2e-receive-order";
  const spool = { candidates: [] };
  const purchase = {
    order: { seller: "Invented Store", order_number: orderNumber, bought_on: "2026-12-01", currency: "USD" },
    lines: [{ name: `${orderNumber} PLA`, total: 40, net_grams: 1000, spools: [spool, spool] }],
    on_order: true,
  };
  const added = await page.request.post(`${api}/invoices/import`, { data: purchase });
  expect(added.status()).toBe(201);
  const [first, second] = rows(fields(await added.json())["spools"]).map((saved) => id(fields(saved)["code"]));

  const orders = `/filament/spools?ordered=true&q=${orderNumber}`;
  await page.goto(orders);
  const list = page.getByRole("region", { name: "On order" });
  await expect(list.getByRole("listitem")).toHaveCount(2);
  await list.getByRole("link", { name: `Receive ${first}` }).click();
  await expect(page).toHaveURL(`/filament/receive?spools=${first}`);
  await expect(page.getByRole("radio", { name: "Holding" })).toBeChecked();
  await page.getByRole("button", { name: "Continue" }).click();
  await page.getByRole("button", { name: "Without labels" }).click();
  await expect(
    page.getByRole("region", { name: `${first} is now in stock` }).getByText("Holding", { exact: true }),
  ).toBeVisible();
  // The receive screen can still be refreshing Places when navigation cancels its read.
  const places = await page.request.get(`${api}/places`);
  expect(places.status()).toBe(200);
  const { not_placed } = fields(await places.json());
  expect(not_placed).toEqual(expect.arrayContaining([expect.objectContaining({ code: first })]));
  expect(not_placed).not.toEqual(expect.arrayContaining([expect.objectContaining({ code: second })]));
  await page.goto("/filament/places");
  const holding = page.getByRole("region", { name: "Holding" });
  await expect(holding.locator(`a[href="/filament/spools/${first}"]`)).toBeVisible();

  await page.goto(orders);
  await expect(list.getByRole("listitem")).toHaveCount(1);
  await expect(list.getByRole("link", { name: `Receive ${second}` })).toBeVisible();
  expect(await read(page, `${spools}/${first}`)).toMatchObject({ on_order: false, place: null });
  expect(await read(page, `${spools}/${second}`)).toMatchObject({ on_order: true, place: null });
  await page.getByRole("navigation", { name: "Filament" }).getByRole("link", { name: "Catalog" }).click();
  await expect(page).toHaveURL("/filament/catalog");
});

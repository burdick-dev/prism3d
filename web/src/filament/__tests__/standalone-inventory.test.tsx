import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { FilamentApp } from "../app";
import { FilamentHost, selfHosted } from "../host";
import { charcoalPage, polyterra } from "./fixtures";
import { FILE, IMPORT, PREVIEW, preview } from "./import-fixtures";
import { choose, REVIEW, review } from "./invoice-fixtures";
import { oceanPage, routes } from "./on-order-fixtures";
import { AMS, places, SHELF_A } from "./place-fixtures";
import { shelf, spool12 } from "./spool-fixtures";

function open(path: string, routes: Parameters<typeof fakeApi>[0] = {}, host = selfHosted) {
  window.history.replaceState(null, "", `/filament/${path}`);
  const api = fakeApi(routes);
  render(
    <FilamentHost value={host}>
      <FilamentApp />
    </FilamentHost>,
  );
  return { api, user: userEvent.setup() };
}

test("standalone ignores the printer filter without losing the inventory search", async () => {
  const { user } = open("spools?in=printers&q=Black", {
    ...routes,
    "GET /api/filament/spools/links": { body: [] },
  });
  expect(await screen.findByRole("button", { name: "In dryers 0" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /^In printers/ })).toBeNull();
  expect(screen.queryByRole("option", { name: /H2D/ })).toBeNull();
  expect(screen.getByRole("link", { name: "Black" })).toBeTruthy();
  expect(screen.queryByRole("link", { name: "Prusa Orange" })).toBeNull();
  await user.clear(screen.getByRole("searchbox", { name: "Find a spool" }));
  expect(screen.getByRole("link", { name: "Prusa Orange" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /^In printers/ })).toBeNull();
});

test("standalone Places and place codes keep storage and manual drying without a linked sensor", async () => {
  const { api, user } = open("places", {
    "GET /api/filament/places": { body: places },
    "GET /api/filament/place-climate": { body: { bindings: [] } },
    "GET /api/filament/reusable-spools": { body: { reusable_spools: [] } },
    [`GET /api/filament/places/${SHELF_A}`]: {
      body: { place: { ...places.places[0], path: "Shelf A" }, shelf: { ...shelf, groups: [] } },
    },
  });
  const link = await screen.findByRole("link", { name: "Shelf A" });
  expect(api.sent("GET", "/api/filament/place-climate").length).toBeGreaterThan(0);
  expect(screen.queryByRole("heading", { name: "Printers" })).toBeNull();
  expect(screen.queryByText(/H2D Workshop|AMS units/)).toBeNull();
  expect(screen.getByRole("button", { name: /Record drying/ })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Add a place" }));
  expect(screen.queryByText(/your printers/)).toBeNull();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  await user.click(link);
  expect(await screen.findByRole("heading", { level: 1, name: "Shelf A" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Edit" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Print place code" }).getAttribute("href")).toBe(
    `/api/filament/labels/places/${SHELF_A}.pdf`,
  );
  expect(screen.queryByRole("list", { name: "External climate" })).toBeNull();
  expect(api.sent("POST", "/api/home-assistant/climate/readings")).toEqual([]);
});

test("a standalone link to a printer place cannot open an AMS editor", async () => {
  const place = places.places.find(({ code }) => code === AMS);
  const { api } = open(`places/${AMS}`, {
    [`GET /api/filament/places/${AMS}`]: { body: { place, shelf } },
  });
  expect(await screen.findByText("Place not found.")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Rename" })).toBeNull();
  expect(screen.getByRole("link", { name: "← Places" }).getAttribute("href")).toBe("/filament/places");
  expect(api.sent("GET", "/api/filament/place-climate")).toEqual([]);
});

test("a standalone slot link opens manual add without looking up a printer or its RFID tag", async () => {
  const { api } = open(
    "spools/new?printer=p&slot=2&tag_kind=bambu_rfid&tag=123",
    {},
    { ...selfHosted, invoiceAi: false },
  );
  expect(api.sent("GET", "/api/filament/printer-slot")).toEqual([]);
  expect(api.sent("GET", "/api/filament/spools/untagged")).toEqual([]);
  expect(screen.getByRole("link", { name: /Choose from catalog/ })).toBeTruthy();
  expect(screen.getByRole("link", { name: /Add from invoice.*PDF or order email/ })).toBeTruthy();
  expect(screen.queryByRole("link", { name: "← Printers" })).toBeNull();
});

test("a catalog link carrying a slot still adds a normal spool with an NFC tag", async () => {
  const { api, user } = open("catalog/colors/polyterra-black?from=printer%3Dp%26slot%3D2", {
    "GET /api/filament/catalog/colors/polyterra-black": { body: charcoalPage },
    "GET /api/filament/catalog/filaments/polymaker-polyterra-pla": { body: polyterra },
    "GET /api/filament/spools": { body: shelf },
    "POST /api/filament/spools": { status: 201, body: { spools: [{ code: "K7Q2M" }] } },
    "GET /api/filament/spools/K7Q2M": { body: { ...spool12, place: null } },
  });
  const add = await screen.findByRole("link", { name: "Add a spool" });
  expect(add.getAttribute("href")).toBe("/filament/spools/new?filament=polymaker-polyterra-pla&color=polyterra-black");
  await user.click(add);
  await user.type(await screen.findByRole("textbox", { name: "NFC tag" }), "04:A2:5B");
  expect(screen.queryByText(/RFID|AMS/)).toBeNull();
  await user.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByRole("region", { name: "Library label" })).toBeTruthy();
  expect(screen.getByText("NFC tag")).toBeTruthy();
  expect(screen.queryByText("RFID tag")).toBeNull();
  const body = nth(api.sent("POST", "/api/filament/spools"), 0).body;
  expect(body).toMatchObject({ color_id: "polyterra-black", nfc_tag: "04:A2:5B" });
  expect(body).not.toHaveProperty("rfid_tag");
  expect(api.sent("GET", "/api/filament/printer-slot")).toEqual([]);
});

test("a standalone spool returns to My spools and offers storage moves and NFC, not slot linking", async () => {
  const { api, user } = open("spools/K7Q2M?from=printers", {
    "GET /api/filament/spools/K7Q2M": { body: { ...spool12, place: null, tags: [], home: null } },
    "GET /api/filament/places": { body: places },
  });
  const tags = within(await screen.findByRole("region", { name: "Tags" }));
  expect(screen.getByRole("link", { name: "← My spools" }).getAttribute("href")).toBe("/filament/spools");
  expect(tags.queryByRole("button", { name: /Link from slot/ })).toBeNull();
  await user.click(tags.getByRole("button", { name: "Add a tag" }));
  expect(screen.getByRole("textbox", { name: "NFC tag ID" })).toBeTruthy();
  expect(screen.queryByText(/RFID|a printer/)).toBeNull();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  await user.click(within(screen.getByRole("region", { name: "Where it is" })).getByRole("button", { name: "Move" }));
  expect(await screen.findByRole("radio", { name: /^Shelf A/ })).toBeTruthy();
  expect(screen.queryByRole("radio", { name: /H2D/ })).toBeNull();
  expect(api.sent("GET", "/api/filament/rfid-tags/unlinked")).toEqual([]);
});

const noParser = { status: 422, body: { code: "no_parser", kind: "image", error: "No parser" } };
const receipt = () => new File(["receipt"], "order.jpg", { type: "image/jpeg" });
const read = "POST /api/ai/invoices/read";
const importPurchase = {
  "GET /api/filament/places": { body: places },
  "POST /api/filament/invoices/import": {
    status: 201,
    body: { spools: ["J4DWT", "P7Q3K", "D4GKR", "B3XR9", "M2FZC"].map((code) => ({ code })) },
  },
};

test("standalone recovery offers manual entry, personal model choices and a way to fix a revoked sign-in", async () => {
  const { api, user } = open("invoice", {
    "GET /api/ai/models/invoice": { body: { preferred: null, backup: null } },
    "GET /api/ai/providers": { body: { providers: [], keeps_keys: false } },
    [REVIEW]: noParser,
    [read]: { status: 409, body: { code: "no_model" } },
  });
  await screen.findByText(/No model chosen for reading invoices/);
  expect(screen.getByText(/Photos and documents that aren’t recognized/)).toBeTruthy();
  await choose(user, receipt());
  const connect = await screen.findByRole("link", { name: "Connect a provider" });
  expect(connect.getAttribute("href")).toBe("/settings#ai-providers");
  expect(screen.getByText(/discards this file/)).toBeTruthy();
  expect(screen.getByRole("link", { name: "Add a spool" }).getAttribute("href")).toStartWith("/filament/catalog");
  await user.click(screen.getByRole("button", { name: "Choose another file" }));
  api.route(read, { status: 502, body: { code: "sign_in_again", error: "Sign in again." } });
  await choose(user, receipt());
  const manage = await screen.findByRole("link", { name: "Manage provider" });
  expect(manage.getAttribute("href")).toBe("/settings#ai-providers");
  expect(api.sent("POST", "/api/filament/invoices/import")).toEqual([]);
});

test("standalone shows why the backup read a photo and imports only the reviewed purchase", async () => {
  const { api, user } = open("invoice", {
    ...importPurchase,
    [REVIEW]: noParser,
    [read]: ({ query }) =>
      query === "?model=preferred"
        ? { status: 502, body: { code: "timeout", error: "Timed out.", backup: true } }
        : { body: { found: { purchase: true } } },
    "POST /api/filament/invoices/review/found": { body: { ...review, vendor: null } },
  });
  await choose(user, receipt());
  await screen.findByText("Read with your backup model. Your preferred model failed: Timed out.");
  expect(screen.getByRole("heading", { name: "Read with AI · order.jpg" })).toBeTruthy();
  expect(api.sent("POST", "/api/filament/invoices/import")).toEqual([]);
  await user.click(screen.getByRole("button", { name: "Choose arrival" }));
  await user.click(screen.getByRole("button", { name: /^On order/ }));
  await user.click(screen.getByRole("button", { name: "Import on order" }));
  await screen.findByRole("heading", { name: "Waiting for delivery" });
  expect(nth(api.sent("POST", "/api/filament/invoices/import"), 0).body).toMatchObject({ on_order: true });
});

test("a host without AI never sends it a document; a parser can still import another file", async () => {
  const pdf = { status: 422, body: { code: "no_parser", kind: "pdf", error: "no parser" } };
  const { api, user } = open("invoice", { ...importPurchase, [REVIEW]: pdf }, { ...selfHosted, invoiceAi: false });
  expect(api.sent("GET", "/api/ai/models/invoice")).toEqual([]);
  expect(screen.queryByRole("link", { name: /model|invoice reading settings/i })).toBeNull();
  expect(screen.queryByText(/with AI|photo/i)).toBeNull();
  await choose(user);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("no_parser");
  expect(api.sent("POST", "/api/ai/invoices/read")).toEqual([]);
  await user.click(screen.getByRole("button", { name: "Choose another file" }));
  api.route(REVIEW, { body: review });
  await choose(user);
  expect(await screen.findByRole("heading", { name: "Review purchase" })).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Bambu Lab parser · invoice.pdf" })).toBeTruthy();
  expect(screen.queryByText(/AMS/)).toBeNull();
  await user.click(screen.getByRole("button", { name: "Choose arrival" }));
  await user.click(screen.getByRole("button", { name: /^On order/ }));
  expect(screen.queryByText(/AMS/)).toBeNull();
  await user.click(screen.getByRole("button", { name: "Import on order" }));
  expect(await screen.findByRole("heading", { name: "Waiting for delivery" })).toBeTruthy();
  expect(screen.queryByText(/AMS/)).toBeNull();
  expect(nth(api.sent("POST", "/api/filament/invoices/import"), 0).body).toMatchObject({ on_order: true });
  expect(api.sent("GET", "/api/ai/models/invoice")).toEqual([]);
  expect(api.sent("POST", "/api/ai/invoices/read")).toEqual([]);
  expect(api.sent("GET", "/api/ai/providers")).toEqual([]);
});

test("receiving a standalone order keeps the manual match but offers no AMS positions", async () => {
  const { user } = open("spools?ordered=true", {
    ...routes,
    "GET /api/filament/spools/P7Q3K": { body: oceanPage },
  });
  await user.click(await screen.findByRole("link", { name: "Ocean Blue" }));
  expect(await screen.findByRole("button", { name: "Choose filament" })).toBeTruthy();
  expect(screen.queryByText(/AMS/)).toBeNull();
  const banner = within(screen.getByRole("region", { name: "On order" }));
  await user.click(banner.getByRole("link", { name: "Receive" }));
  expect(await screen.findByRole("radio", { name: /^Shelf A/ })).toBeTruthy();
  expect(screen.queryByRole("radio", { name: /H2D/ })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Continue" }));
  expect(screen.getByText("Confirming moves this roll into stock.")).toBeTruthy();
});

test("standalone can map a printer location from an import file to local storage", async () => {
  const { user, api } = open("import", {
    ...routes,
    [PREVIEW]: { body: preview },
    [IMPORT]: { status: 201, body: { spools: 12, codes: ["F4JTZ"], places_created: 0, skipped: 2 } },
  });
  await user.click(screen.getByRole("radio", { name: /^3D Filament Profiles/ }));
  await user.upload(screen.getByLabelText("Choose a file"), new File([FILE], "spools.csv"));
  await screen.findByText("3D Filament Profiles CSV · 14 spools · 9 filaments");
  await user.click(screen.getByRole("button", { name: "Next: filaments" }));
  await user.click(screen.getByRole("button", { name: "Next: places" }));
  const destination = screen.getByRole("combobox", { name: "Place for spools on a printer" });
  await within(destination).findByRole("option", { name: "Shelf A" });
  expect(within(destination).queryByRole("option", { name: /H2D/ })).toBeNull();
  expect(screen.queryByText(/AMS/)).toBeNull();
  await user.selectOptions(destination, "Shelf A");
  await user.click(screen.getByRole("button", { name: "Next: check" }));
  await user.click(screen.getByRole("button", { name: /^Import \d+ spools/ }));
  expect(nth(api.sent("POST", "/api/filament/import"), 0).body).toMatchObject({ on_printer: { place: SHELF_A } });
});

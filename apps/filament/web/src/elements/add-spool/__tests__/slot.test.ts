import { expect, test } from "bun:test";
import { screen, waitFor, within } from "../../../__tests__/fixture";
import { addSpoolHref } from "../../../add-spool/address";
import { today } from "../../../add-spool/form";
import { cotton, polyterra } from "../../../catalog/__tests__/fixtures";
import type { UnlinkedSlot, UntaggedSpool } from "../../../data/rfid-tags";
import { addPath, matchedSlot, mountAdd, slotParams, slotPath, slotReview, slotTag, untaggedPath } from "./fixture";

const search = `?${slotParams}`;
const tagged = { kind: "bambu_rfid", value: slotTag, printer: "printer-1", unit_id: 0, slot: 3 };
const existing: UntaggedSpool = {
  code: "G7QXA",
  name: "Charcoal Black",
  remaining_grams: 670,
  color_id: "polyterra-black",
  place: "Shelf A",
};

test("a printer slot sets remaining weight, destination and RFID tag and saves one spool", async () => {
  const { api, user } = await mountAdd(search);
  const remaining = await screen.findByRole("textbox", { name: "Remaining now" });
  expect(remaining).toHaveProperty("value", "800 g");
  expect(screen.queryByRole("textbox", { name: "How many" })).toBeNull();
  expect(screen.getByRole("textbox", { name: "Place" })).toHaveProperty("value", "H2D Workshop A › Position 3");
  expect(screen.getByRole("textbox", { name: "Place" })).toHaveProperty("readOnly", true);
  expect(screen.getByRole("textbox", { name: "RFID tag" })).toHaveProperty("value", slotTag);
  expect(screen.getByRole("link", { name: "← Printers" }).getAttribute("href")).toBe("/");
  await user.type(screen.getByRole("textbox", { name: "Price" }), "24.99");
  await user.type(screen.getByRole("textbox", { name: "Purchased from" }), "Bambu Lab store");
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() =>
    expect(window.location.pathname + window.location.search).toBe("/filament/spools/K7Q2M?from=printers"),
  );
  const [request] = api.sent("POST", addPath);
  expect(request?.headers.get("X-Filament-Placement-Review")).toBe(slotReview);
  expect(request?.body).toEqual({
    color_id: "polyterra-black",
    count: 1,
    starting_weight_grams: 1000,
    bought_as: "spool",
    empty_spool_weight_grams: 145,
    price: 24.99,
    currency: "USD",
    seller: "Bambu Lab store",
    size: { weight: 1000, diameter: 1.75, refill: false },
    bought_on: today(),
    remaining_weight_grams: 800,
    rfid_tag: tagged,
    place: "place-h2d",
    position: 3,
  });
  expect(Object.fromEntries(new URLSearchParams(api.sent("GET", slotPath)[0]?.query))).toEqual({
    tag_kind: "bambu_rfid",
    tag: slotTag,
    brand: "Polymaker",
    product: "PolyTerra PLA",
    color: "#2B2B2B",
    printer: "printer-1",
    unit_id: "0",
    slot: "3",
  });
});

test("slot Save waits for untagged spools, then enables if there is no matching spool", async () => {
  const pending = Promise.withResolvers<{ body: { spools: UntaggedSpool[] } }>();
  await mountAdd(search, { [`GET ${untaggedPath}`]: () => pending.promise });
  const save = await screen.findByRole("button", { name: "Save" });
  expect(save).toHaveProperty("disabled", true);
  pending.resolve({ body: { spools: [] } });
  await waitFor(() => expect(save).toHaveProperty("disabled", false));
  expect(screen.queryByRole("dialog", { name: "Which of your spools is this?" })).toBeNull();
});

test("a failed check for an existing untagged spool keeps Save unavailable", async () => {
  await mountAdd(search, { [`GET ${untaggedPath}`]: { status: 503 } });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("untagged-unread");
  expect(screen.getByRole("button", { name: "Save" })).toHaveProperty("disabled", true);
});

test("an existing spool is linked, and refusal re-enables adding a separate spool", async () => {
  const linkPath = `/api/filament/spools/${existing.code}/rfid-tag`;
  const pending = Promise.withResolvers<{ status: number; body: { error: string } }>();
  const { api, user } = await mountAdd(search, {
    [`GET ${untaggedPath}`]: { body: { spools: [existing, { ...existing, code: "R4C5B", color_id: "another" }] } },
    [`POST ${linkPath}`]: () => pending.promise,
  });
  const dialog = within(await screen.findByRole("dialog", { name: "Which of your spools is this?" }));
  expect(dialog.queryByRole("button", { name: "This one, spool R4C5B" })).toBeNull();
  await user.click(dialog.getByRole("button", { name: /^Show all untagged spools/ }));
  expect(dialog.getByRole("button", { name: "This one, spool R4C5B" }).tagName).toBe("BUTTON");
  await user.click(dialog.getByRole("button", { name: "This one, spool G7QXA" }));
  const fresh = dialog.getByRole("button", { name: "Add as a new spool" });
  expect(fresh).toHaveProperty("disabled", true);
  pending.resolve({ status: 409, body: { error: "The printer does not read that RFID tag in that slot now." } });
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("rfid-link-refused");
  expect(api.sent("POST", linkPath)[0]?.body).toEqual(tagged);
  await user.click(fresh);
  expect(screen.queryByRole("dialog", { name: "Which of your spools is this?" })).toBeNull();
  expect(screen.getByRole("button", { name: "Save" })).toHaveProperty("disabled", false);
});

test("a slot with an already-linked spool offers to open it, not create another", async () => {
  await mountAdd(search, {
    [`GET ${slotPath}`]: {
      body: {
        ...matchedSlot,
        spool: { code: "K7Q2M", color_name: "Charcoal Black", remaining_weight_grams: 800 },
      },
    },
  });
  await screen.findByRole("heading", { name: "Already one of your spools" });
  expect(screen.getByRole("link", { name: "Open spool K7Q2M" }).getAttribute("href")).toBe("/filament/spools/K7Q2M");
  expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
});

test("an unmatched or untagged slot sends the person to the catalog, not to Save", async () => {
  await mountAdd(search, { [`GET ${slotPath}`]: { body: { ...matchedSlot, color: null } } });
  await screen.findByRole("heading", { name: "Color not found" });
  expect(screen.getByRole("link", { name: "Go to the catalog" }).getAttribute("href")).toBe("/filament/catalog");
  const params = new URLSearchParams(slotParams);
  params.delete("tag");
  await mountAdd(`?${params}`);
  await screen.findByRole("heading", { name: "Color not found" });
  expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
});

test("changing the catalog color keeps the slot and computes weight with the new color", async () => {
  await mountAdd(search);
  const change = await screen.findByRole("link", { name: "Change" });
  const href = new URL(change.getAttribute("href") ?? "", window.location.origin);
  const selected = new URL(
    addSpoolHref(polyterra.filament.id, cotton.id, href.searchParams.get("from") ?? ""),
    window.location.origin,
  );
  const freshReview = "1ac624af-7454-4dd9-a838-cf5d85daaecf";
  const { api, user } = await mountAdd(selected.search, {
    [`GET ${slotPath}`]: { body: { ...matchedSlot, placement_review: freshReview } },
  });
  expect(await screen.findByRole("textbox", { name: "RFID tag" })).toHaveProperty("value", slotTag);
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(window.location.search).toBe("?from=printers"));
  const [request] = api.sent("POST", addPath);
  expect(request?.headers.get("X-Filament-Placement-Review")).toBe(freshReview);
  expect(request?.body).toMatchObject({
    color_id: cotton.id,
    starting_weight_grams: 1000,
    remaining_weight_grams: 800,
    rfid_tag: tagged,
    place: "place-h2d",
    position: 3,
  });
});

test("a slot draft rejects remaining weight above starting weight", async () => {
  const { api, user } = await mountAdd(search);
  const left = await screen.findByRole("textbox", { name: "Remaining now" });
  await user.clear(left);
  await user.type(left, "1200 g");
  await user.click(screen.getByRole("button", { name: "Save" }));
  expect(left.getAttribute("aria-invalid")).toBe("true");
  expect(api.sent("POST", addPath)).toEqual([]);
});

test("a spool added by hand can take one unlinked RFID tag from the reported slot", async () => {
  const unlinked: UnlinkedSlot = {
    ...tagged,
    holder: null,
    place: "H2D Workshop A",
    position: 3,
    filament: "Charcoal Black",
    brand: "Polymaker",
    placement_review: slotReview,
  };
  const { api, user } = await mountAdd(undefined, {
    "GET /api/filament/rfid-tags/unlinked": { body: { slots: [unlinked] } },
  });
  const count = await screen.findByRole("textbox", { name: "How many" });
  await user.clear(count);
  await user.type(count, "3");
  expect(screen.getByRole("textbox", { name: "RFID tag" })).toHaveProperty("value", "None");
  await user.click(await screen.findByRole("button", { name: "Use a tag from an AMS…" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Link an RFID tag" }));
  await user.click(await dialog.findByRole("button", { name: "Link H2D Workshop A · Position 3" }));
  expect(screen.queryByRole("dialog", { name: "Link an RFID tag" })).toBeNull();
  expect(screen.getByRole("textbox", { name: "How many" })).toHaveProperty("readOnly", true);
  expect(screen.getByRole("textbox", { name: "How many" })).toHaveProperty("value", "1");
  expect(screen.getByRole("textbox", { name: "RFID tag" })).toHaveProperty("value", slotTag);
  expect(screen.getByRole("textbox", { name: "Place" })).toHaveProperty("value", "H2D Workshop A · Position 3");
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools/K7Q2M"));
  const [request] = api.sent("POST", addPath);
  expect(request?.headers.get("X-Filament-Placement-Review")).toBe(slotReview);
  expect(request?.body).toMatchObject({ count: 1, rfid_tag: tagged });
});

test("linking an existing spool uses only its RFID endpoint and leaves a slot return path", async () => {
  const linkPath = `/api/filament/spools/${existing.code}/rfid-tag`;
  const { api, user } = await mountAdd(search, {
    [`GET ${untaggedPath}`]: { body: { spools: [existing] } },
    [`POST ${linkPath}`]: { body: { code: existing.code } },
  });
  const dialog = within(await screen.findByRole("dialog", { name: "Which of your spools is this?" }));
  await user.click(dialog.getByRole("button", { name: "This one, spool G7QXA" }));
  await waitFor(() =>
    expect(window.location.pathname + window.location.search).toBe("/filament/spools/G7QXA?from=printers"),
  );
  expect(api.sent("POST", linkPath)[0]?.headers.get("X-Filament-Placement-Review")).toBe(slotReview);
  expect(api.sent("POST", addPath)).toEqual([]);
});

test("cancelling the untagged spool choice leaves Filament for Printers", async () => {
  const { api, user } = await mountAdd(search, { [`GET ${untaggedPath}`]: { body: { spools: [existing] } } });
  const dialog = within(await screen.findByRole("dialog", { name: "Which of your spools is this?" }));
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(api.navigations()).toEqual(["/"]);
  expect(api.sent("POST", addPath)).toEqual([]);
});

test("standalone ignores a printer slot link without reading RFID and still permits manual NFC", async () => {
  const { api } = await mountAdd(search, {}, { standalone: true, host: false });
  expect((await screen.findByRole("link", { name: /^Add from invoice/ })).getAttribute("data-accepts")).toBe(
    "documents",
  );
  expect(screen.getByRole("link", { name: /^Choose from catalog/ }).getAttribute("href")).toBe("/filament/catalog");
  expect(screen.queryByRole("link", { name: "← Printers" })).toBeNull();
  expect(api.sent("GET", slotPath)).toEqual([]);
  expect(api.sent("GET", untaggedPath)).toEqual([]);
  const manual = await mountAdd(undefined, {}, { standalone: true });
  await manual.user.type(await screen.findByRole("textbox", { name: "NFC tag" }), "04:A2:5B");
  expect(screen.queryByRole("textbox", { name: "RFID tag" })).toBeNull();
  await manual.user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools/K7Q2M"));
  const body = manual.api.sent("POST", addPath)[0]?.body;
  expect(body).toMatchObject({ nfc_tag: "04:A2:5B" });
  expect(body).not.toHaveProperty("rfid_tag");
});

import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { today } from "../add-spool/form";
import { FilamentApp } from "../app";
import type { PrinterSlot } from "../data/printer-slot";
import { attribution, cotton, polyterra } from "./fixtures";
import { spool12 } from "./spool-fixtures";

const TAG = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
const review = "86749745-2e6c-4a7d-b6cc-7d2e981af16b";
const SLOT = new URLSearchParams({
  printer: "printer-1",
  slot: "3",
  unit_id: "0",
  unit: "AMS 1",
  tag_kind: "bambu_rfid",
  tag: TAG,
  brand: "Polymaker",
  product: "PolyTerra PLA",
  material: "PLA",
  color: "#2B2B2B",
  remaining: "80",
});
const MATCHED: PrinterSlot = {
  spool: null,
  color: { filament_id: "polymaker-polyterra-pla", color_id: "polyterra-black" },
  place: { code: "place-h2d", name: "H2D Workshop A", position: 3 },
  placement_review: review,
};

function open(slot: PrinterSlot, search = SLOT) {
  window.history.replaceState(null, "", `/filament/spools/new?${search}`);
  const api = fakeApi({
    "GET /api/filament/printer-slot": { body: slot },
    "GET /api/filament/spools/untagged": { body: { spools: [] } },
    "GET /api/filament/catalog/filaments/polymaker-polyterra-pla": { body: polyterra },
    "POST /api/filament/spools": { status: 201, body: { spools: [{ id: "spool-12", code: "K7Q2M" }] } },
    "GET /api/filament/spools/K7Q2M": { body: spool12 },
    "GET /api/filament/catalog/colors/polyterra-white": {
      body: { attribution, filament: polyterra.filament, color: cotton, owned: 0 },
    },
  });
  render(<FilamentApp />);
  return api;
}

const field = (name: string) => screen.getByRole("textbox", { name }) as HTMLInputElement;

describe("adding the spool in a printer's slot", () => {
  test("opens filled in from the slot, with its place and tag", async () => {
    const api = open(MATCHED);
    expect(
      await screen.findByText(
        "Polymaker PolyTerra PLA in Charcoal Black, read from Position 3 on H2D Workshop A. Add the price and seller, then save.",
      ),
    ).toBeTruthy();
    expect(screen.getByRole("link", { name: "← Printers" }).getAttribute("href")).toBe("/");
    expect(field("Remaining now").value).toBe("800 g");
    expect(screen.queryByRole("textbox", { name: "How many" })).toBeNull();
    expect(field("Place").value).toBe("H2D Workshop A › Position 3");
    expect(field("Place").readOnly).toBe(true);
    expect(field("RFID tag").value).toBe(TAG);
    expect(screen.queryByText(/its own code|links it to the slot/)).toBeNull();
    const [asked] = api.sent("GET", "/api/filament/printer-slot");
    expect(Object.fromEntries(new URLSearchParams(asked?.query))).toEqual({
      tag_kind: "bambu_rfid",
      tag: TAG,
      brand: "Polymaker",
      product: "PolyTerra PLA",
      color: "#2B2B2B",
      printer: "printer-1",
      unit_id: "0",
      slot: "3",
    });
  });

  test("saves one spool with its tag, place and what is left, then opens it", async () => {
    const user = userEvent.setup();
    const api = open(MATCHED);
    await user.type(await screen.findByRole("textbox", { name: "Price" }), "24.99");
    await user.type(field("Purchased from"), "Bambu Lab store");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Aqua Blue" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "← Printers" }).getAttribute("href")).toBe("/");
    const [added] = api.sent("POST", "/api/filament/spools");
    expect(added?.headers.get("X-Filament-Placement-Review")).toBe(review);
    expect(added?.body).toEqual({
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
      rfid_tag: { kind: "bambu_rfid", value: TAG, printer: "printer-1", unit_id: 0, slot: 3 },
      place: "place-h2d",
      position: 3,
    });
  });

  test("refuses more left than it started with", async () => {
    const user = userEvent.setup();
    const api = open(MATCHED);
    const left = await screen.findByRole("textbox", { name: "Remaining now" });
    await user.clear(left);
    await user.type(left, "1200 g");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(screen.getByText("Enter what is left in grams, more than 0 and up to the starting weight.")).toBeTruthy();
    expect(api.sent("POST", "/api/filament/spools")).toEqual([]);
  });

  test("a slot a spool already has opens that spool instead", async () => {
    open({ ...MATCHED, spool: { code: "K7Q2M", color_name: "Charcoal Black", remaining_weight_grams: 800 } });
    expect(await screen.findByRole("heading", { level: 1, name: "Already one of your spools" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "Open spool K7Q2M" }).getAttribute("href")).toBe("/filament/spools/K7Q2M");
  });

  test("a slot the catalog has no color for sends you to the catalog", async () => {
    open({ ...MATCHED, color: null });
    expect(await screen.findByRole("heading", { level: 1, name: "Color not found" })).toBeTruthy();
    expect(
      screen.getByText(
        "The catalog has no color of Polymaker PolyTerra PLA close to #2B2B2B. Choose its color from the catalog to add it.",
      ),
    ).toBeTruthy();
  });

  test("a link without a tag says the slot can't be added from the printer", async () => {
    const untagged = new URLSearchParams(SLOT);
    untagged.delete("tag_kind");
    untagged.delete("tag");
    open(MATCHED, untagged);
    expect(await screen.findByRole("heading", { level: 1, name: "Color not found" })).toBeTruthy();
    expect(screen.getByText(/^This slot has no RFID tag, so it can't be added from the printer\./)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
  });
});

describe("choosing another color for a printer's slot", () => {
  test("keeps the slot's tag, place and what is left", async () => {
    const user = userEvent.setup();
    const api = open(MATCHED);
    const change = await screen.findByRole<HTMLAnchorElement>("link", { name: "Change" });
    expect(new URL(change.href).searchParams.get("from")).toBe(SLOT.toString());
    await user.click(change);
    const newReview = "1ac624af-7454-4dd9-a838-cf5d85daaecf";
    api.route("GET /api/filament/printer-slot", { body: { ...MATCHED, placement_review: newReview } });
    await user.click(await screen.findByRole("link", { name: cotton.name }));
    await user.click(await screen.findByRole("link", { name: "Add a spool" }));
    expect(
      await screen.findByText(/^Polymaker PolyTerra PLA in Cotton White, read from Position 3 on H2D Workshop A/),
    ).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Aqua Blue" })).toBeTruthy();
    const [added] = api.sent("POST", "/api/filament/spools");
    expect(added?.headers.get("X-Filament-Placement-Review")).toBe(newReview);
    expect(added?.body).toMatchObject({
      color_id: "polyterra-white",
      remaining_weight_grams: 800,
      rfid_tag: { kind: "bambu_rfid", value: TAG, printer: "printer-1", unit_id: 0, slot: 3 },
      place: "place-h2d",
      position: 3,
    });
  });
});

import { mount } from "../../../__tests__/fixture";
import { card, page, polyterra } from "../../../catalog/__tests__/fixtures";
import type { PrinterSlot } from "../../../data/printer-slot";

export const addPath = "/api/filament/spools";
export const slotPath = "/api/filament/printer-slot";
export const untaggedPath = "/api/filament/spools/untagged";
export const filamentPath = `/api/filament/catalog/filaments/${polyterra.filament.id}`;
export const templateSearch = "?filament=polymaker-polyterra-pla&color=polyterra-black";
export const slotTag = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
export const slotReview = "86749745-2e6c-4a7d-b6cc-7d2e981af16b";
export const slotParams = new URLSearchParams({
  printer: "printer-1",
  slot: "3",
  unit_id: "0",
  unit: "AMS 1",
  tag_kind: "bambu_rfid",
  tag: slotTag,
  brand: "Polymaker",
  product: "PolyTerra PLA",
  material: "PLA",
  color: "#2B2B2B",
  remaining: "80",
});
export const matchedSlot: PrinterSlot = {
  spool: null,
  color: { filament_id: polyterra.filament.id, color_id: "polyterra-black" },
  place: { code: "place-h2d", name: "H2D Workshop A", position: 3 },
  placement_review: slotReview,
};

export function mountAdd(
  search = templateSearch,
  routes: Parameters<typeof mount>[1] = {},
  options: Parameters<typeof mount>[2] = {},
) {
  document.body.replaceChildren();
  window.history.replaceState(null, "", `/filament/spools/new${search}`);
  return mount(
    "filament-add-spool",
    {
      [`GET ${filamentPath}`]: { body: polyterra },
      [`GET ${slotPath}`]: { body: matchedSlot },
      [`GET ${untaggedPath}`]: { body: { spools: [] } },
      [`POST ${addPath}`]: { status: 201, body: { spools: [{ code: "K7Q2M" }] } },
      "GET /api/filament/catalog/filaments": ({ query }) => ({
        body: page(
          new URLSearchParams(query).get("q") === "polyterra" ? [card(polyterra.filament.id, "PolyTerra PLA")] : [],
        ),
      }),
      ...routes,
    },
    { narrow: false, ...options, attributes: { search } },
  );
}

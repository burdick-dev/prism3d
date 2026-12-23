import { attribution } from "../../catalog/__tests__/fixtures";
import type { OnOrderSpool } from "../../data/on-order";
import type { UsedUpSpool } from "../../data/spool-changes";
import type { FilamentName, Group, ListedSpool, PlaceKind, Shelf, SpoolPlace } from "../../data/spools";

export const filament = (
  brand: string,
  name: string,
  material = "PLA",
  id = `${brand} ${name}`.toLowerCase().replaceAll(" ", "-"),
): FilamentName => ({ id, brand, name, material, diameters: [1.75], drying: null });

export function listed(code: string, color: string, extra: Partial<ListedSpool> = {}): ListedSpool {
  return {
    id: `spool-${code}`,
    code,
    color: { id: color.toLowerCase(), name: color, hex: "#5ebddb", hexes: [], transmission_distance: null },
    place: null,
    remaining_grams: 1000,
    starting_grams: 1000,
    running_low: false,
    seller: null,
    order_number: null,
    ...extra,
  };
}

export const place = (kind: PlaceKind, name: string, code: string): SpoolPlace => ({
  code,
  name,
  kind,
  path: name,
  column: null,
  row: null,
  position: null,
});

export const groups: Group[] = [
  {
    filament: filament("Polymaker", "PolyTerra PLA"),
    spools: [
      listed("K7Q2M", "Aqua Blue", {
        place: { ...place("ams", "H2D Workshop A", "A42"), path: "H2D Workshop A, position 2", position: 2 },
        remaining_grams: 640,
      }),
      listed("B3XR9", "Black", { remaining_grams: 210, running_low: true }),
    ],
  },
  {
    filament: filament("Prusament", "PETG", "PETG"),
    spools: [listed("M2FZC", "Prusa Orange", { place: place("shelf", "Shelf A", "S42") })],
  },
];

export const shelf: Shelf = {
  attribution,
  counts: { spools: 3, in_printers: 1, drying: 0, running_low: 1, used_up: 1, on_order: 0 },
  groups,
};

export const empty: Shelf = {
  attribution: null,
  counts: { spools: 0, in_printers: 0, drying: 0, running_low: 0, used_up: 0, on_order: 0 },
  groups: [],
};

export const archived: UsedUpSpool = {
  id: "s9",
  code: "J9KDS",
  color: { id: "older-aqua", name: "Aqua Blue", hex: "5ebddb", hexes: [], transmission_distance: null },
  filament: filament("Polymaker", "PolyTerra PLA"),
  remaining_grams: 0,
  starting_grams: 1000,
  price: 19.99,
  currency: "USD",
  archived_at: "2026-11-28T10:00:00Z",
  reason: null,
  seller: null,
  order_number: null,
};

const jade: OnOrderSpool = {
  id: "ordered-jade",
  code: "J4DWT",
  filament: filament("Bambu Lab", "PLA Basic"),
  color: { id: "white", name: "Jade White", hex: "#ffffff", hexes: [], transmission_distance: null },
  to_choose: null,
  starting_grams: 1000,
  price: 24,
  currency: "USD",
  bought_on: "2026-11-28",
  seller: "Bambu Lab",
  order_number: "BL-10482",
};
export const ordered: OnOrderSpool[] = [
  jade,
  { ...jade, id: "ordered-ocean", code: "P7Q3K", filament: null, color: null, to_choose: "Ocean Blue" },
  { ...jade, id: "ordered-last", code: "Z8RTM", order_number: null, seller: null },
];

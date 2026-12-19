// Spool answers shaped like the filament service's, for the filament app's tests.
import type { Group, ListedSpool, Shelf, Spool } from "../data/spools";
import { attribution } from "./fixtures";

const polyterra = {
  id: "polymaker-polyterra-pla",
  brand: "Polymaker",
  name: "PolyTerra PLA",
  material: "PLA",
  diameters: [1.75],
  drying: { temperature: 55, hours: 6 },
};

const petg = {
  id: "prusa-petg",
  brand: "Prusament",
  name: "PETG",
  material: "PETG",
  diameters: [1.75],
  drying: { temperature: 65, hours: 4 },
};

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

export const groups: Group[] = [
  {
    filament: polyterra,
    spools: [
      listed("K7Q2M", "Aqua Blue", {
        place: {
          code: "h2d",
          name: "H2D Workshop A",
          kind: "ams",
          path: "H2D Workshop A, position 2",
          column: null,
          row: null,
          position: 2,
        },
        remaining_grams: 640,
      }),
      listed("B3XR9", "Black", { remaining_grams: 210, running_low: true }),
    ],
  },
  {
    filament: petg,
    spools: [
      listed("M2FZC", "Prusa Orange", {
        place: { code: "a", name: "Shelf A", kind: "shelf", path: "Shelf A", column: null, row: null, position: null },
      }),
    ],
  },
];

export const shelf: Shelf = {
  attribution,
  counts: { spools: 3, in_printers: 1, drying: 0, running_low: 1, used_up: 1, on_order: 0 },
  groups,
};

export const spool12: Spool = {
  ...listed("K7Q2M", "Aqua Blue", {
    place: {
      code: "h2d",
      name: "H2D Workshop A",
      kind: "ams",
      path: "H2D Workshop A, position 2",
      column: null,
      row: null,
      position: 2,
    },
    remaining_grams: 640,
  }),
  custom: false,
  color: { id: "aqua", name: "Aqua Blue", hex: "5ebddb", hexes: [], transmission_distance: 1.5 },
  filament: { ...polyterra, density: 1.32 },
  // The spool's own copy: 55 MPa, where the catalog's PolyTerra page now says 52.
  datasheet: [
    {
      property: "tensile_strength",
      direction: "XY",
      value: 55,
      plus_minus: null,
      low: null,
      high: null,
      approximate: false,
      made: null,
      unit: "MPa",
      standard: "ISO 527",
      source: "ofdb",
    },
  ],
  bought_as: "spool",
  holder: { kind: "own", empty_grams: 145 },
  bought_on: "2026-12-01",
  seller: "Polymaker",
  order_number: "112-4471",
  price: "24.99",
  currency: "USD",
  lot: "PM2411-07",
  notes: "Strings a little above 220 °C.",
  added_at: "2026-12-01T10:00:00Z",
  archived_at: null,
  removed_at: null,
  on_order: false,
  archive_reason: null,
  home: { code: "a", path: "Shelf A", column: null, row: null },
  tags: [
    {
      id: "rfid",
      kind: "bambu_rfid",
      value: "6A1F00112233C2D0",
      added_at: "2026-12-09T10:00:00Z",
      released_at: null,
    },
    { id: "nfc", kind: "nfc", value: "04:A2:5B:7C:91:3E:80", added_at: "2026-12-01T10:00:00Z", released_at: null },
  ],
  history: [
    {
      kind: "added",
      detail: { grams: 1000, bought_as: "spool", price: "24.99", currency: "USD", seller: "Polymaker" },
      at: "2026-12-01T10:00:00Z",
    },
    { kind: "weighed", detail: { from: 682, to: 640 }, at: "2026-12-10T10:00:00Z" },
  ],
  drying: [],
  prints: [],
};

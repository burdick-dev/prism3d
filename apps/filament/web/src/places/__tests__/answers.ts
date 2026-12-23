import type { Chip, OnePlace, PlaceCard, Places } from "../../data/places";
import type { FilamentName, Group, ListedSpool, SpoolPlace } from "../../data/spools";

const panchroma: FilamentName = {
  id: "panchroma-basic-pla",
  brand: "Panchroma",
  name: "Basic PLA",
  material: "PLA",
  diameters: [1.75],
  drying: { temperature: 50, hours: 6 },
};
const jayo: FilamentName = {
  id: "jayo-petg",
  brand: "JAYO",
  name: "PETG",
  material: "PETG",
  diameters: [1.75],
  drying: { temperature: 65, hours: 6 },
};

export function chip(code: string, color: string, more: Partial<Chip> = {}): Chip {
  return {
    id: `spool-${code}`,
    code,
    color: { id: color.toLowerCase(), name: color, hex: "336699", hexes: [], transmission_distance: null },
    filament: panchroma,
    remaining_grams: 1000,
    starting_grams: 1000,
    running_low: false,
    column: null,
    row: null,
    position: null,
    home: null,
    taken_out: null,
    ...more,
  };
}

export const at = (column: number, row: number) => ({ column, row });

export function place(code: string, name: string, more: Partial<PlaceCard> = {}): PlaceCard {
  return {
    code,
    name,
    kind: "shelf",
    columns: 1,
    rows: 1,
    dehumidifier: false,
    position: 0,
    printer: null,
    label: null,
    unit_model: null,
    positions: null,
    attached: false,
    last_dried: null,
    reported: [],
    notes: [],
    spools: [],
    ...more,
  };
}

export const SHELF_A = "SH2";
export const CABINET = "CB3";
export const RACK_C = "RC4";
export const DRYER = "DR5";
export const AMS = "AM6";
export const LEFT = "EX7";
export const RIGHT = "EY8";
export const DETACHED = "DT9";
export const secondReview = "455b9f26-8d46-446c-a117-87a180b32f62";
export const thirdReview = "22b3f526-087b-4fd3-a449-a36c8fb0b97a";
export const holderReview = "f90698a7-b99b-4812-b249-e9fe51f733a9";
export const h2d = { id: "printer-h2d", name: "H2D Workshop", model: "Bambu Lab H2D", offline: false };

function ams(code: string, name: string, more: Partial<PlaceCard> = {}) {
  return place(code, name, {
    kind: "ams",
    columns: null,
    rows: null,
    printer: h2d,
    unit_model: "AMS 2 Pro",
    positions: 4,
    attached: true,
    ...more,
  });
}

function holder(code: string, label: string, more: Partial<PlaceCard> = {}) {
  return place(code, `H2D Workshop ${label}`, {
    kind: "external",
    columns: null,
    rows: null,
    printer: h2d,
    attached: true,
    label,
    ...more,
  });
}

const crowd = Array.from({ length: 13 }, (_, i) =>
  chip(`CRWD${"ABCDEFGHJKMNP"[i]}`, `Color ${i}`, i < 4 ? { filament: jayo, running_low: true } : {}),
);

export const places: Places = {
  places: [
    place(SHELF_A, "Shelf A", {
      columns: 3,
      rows: 2,
      spools: [
        chip("D4GKR", "Black", { remaining_grams: 95, running_low: true, ...at(1, 1) }),
        chip("B3XR9", "Azure Blue", at(2, 1)),
        chip("E5NHT", "Jade White", at(2, 2)),
        chip("X3CPV", "Galaxy Black"),
      ],
    }),
    place(CABINET, "Dry cabinet", {
      kind: "cabinet",
      rows: 2,
      dehumidifier: true,
      spools: [chip("P5TGH", "Charcoal", { filament: jayo, ...at(1, 1) })],
    }),
    place(RACK_C, "Rack C", { columns: 4, rows: 6, spools: crowd }),
    place(DRYER, "Sunlu dryer", { kind: "dryer", columns: null, rows: null, spools: [chip("M2FZC", "Cherry Red")] }),
    ams(AMS, "H2D Workshop A", {
      placement_reviews: [
        { position: 2, token: secondReview },
        { position: 3, token: thirdReview },
      ],
      spools: [chip("K7Q2M", "Aqua Blue", { position: 2 }), chip("C3MWP", "Bambu Green", { position: 1 })],
    }),
    holder(LEFT, "External left", { placement_reviews: [{ position: null, token: holderReview }] }),
    holder(RIGHT, "External right", { spools: [chip("R7YDQ", "White")] }),
    ams(DETACHED, "H2D Workshop B", {
      unit_model: "AMS HT",
      positions: 1,
      attached: false,
      spools: [chip("F4JTZ", "Orange")],
    }),
  ],
  not_placed: [],
};

export const inRack = (column: number | null, row: number | null): SpoolPlace => ({
  code: RACK_C,
  name: "Rack C",
  kind: "shelf",
  path: row === null ? "Rack C" : `Rack C, column ${column}, row ${row}`,
  column,
  row,
  position: null,
});

export function listed(code: string, name: string, fields: Partial<ListedSpool> = {}): ListedSpool {
  return {
    id: `spool-${code}`,
    code,
    color: { id: name.toLowerCase(), name, hex: "#5ebddb", hexes: [], transmission_distance: null },
    place: null,
    remaining_grams: 1000,
    starting_grams: 1000,
    running_low: false,
    seller: null,
    order_number: null,
    ...fields,
  };
}

const grouped: Group[] = [
  {
    filament: { ...panchroma, id: "polyterra-pla", brand: "Polymaker", name: "PolyTerra PLA" },
    spools: [
      listed("K7Q2M", "Aqua Blue", { place: inRack(1, 1), remaining_grams: 640 }),
      listed("B3XR9", "Black", { place: inRack(null, null), remaining_grams: 210, running_low: true }),
    ],
  },
  {
    filament: { ...jayo, id: "prusa-petg", brand: "Prusament" },
    spools: [listed("M2FZC", "Prusa Orange", { place: inRack(1, 1) })],
  },
];

export const rack: OnePlace = {
  place: {
    code: RACK_C,
    name: "Rack C",
    kind: "shelf",
    path: "Rack C",
    columns: 4,
    rows: 6,
    dehumidifier: false,
    last_dried: null,
  },
  shelf: {
    attribution: "Invented catalog",
    counts: { spools: 3, in_printers: 0, drying: 0, running_low: 1, used_up: 0, on_order: 0 },
    groups: grouped,
  },
};

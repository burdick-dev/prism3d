// Places as the filament service answers them, for the Places and One place tests.

import type { Chip, PlaceCard, Places } from "../data/places";
import type { FilamentName } from "../data/spools";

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

/** A spool chip at a column and row. */
export const at = (column: number, row: number) => ({ column, row });

export function place(id: string, name: string, more: Partial<PlaceCard> = {}): PlaceCard {
  return {
    id,
    code: CODES[id] ?? "ZZZ",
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

export const SHELF_A = "0f6c2f6e-0000-4000-8000-00000000000a";
export const CABINET = "0f6c2f6e-0000-4000-8000-00000000000b";
export const RACK_C = "0f6c2f6e-0000-4000-8000-00000000000c";
export const DRYER = "0f6c2f6e-0000-4000-8000-00000000000d";
export const AMS = "0f6c2f6e-0000-4000-8000-00000000000e";
export const LEFT = "0f6c2f6e-0000-4000-8000-00000000000f";
export const RIGHT = "0f6c2f6e-0000-4000-8000-000000000010";
export const DETACHED = "0f6c2f6e-0000-4000-8000-000000000011";

/** Each place's code, which its page address and label use. */
export const CODES: Record<string, string> = {
  [SHELF_A]: "SH2",
  [CABINET]: "CB3",
  [RACK_C]: "RC4",
  [DRYER]: "DR5",
  [AMS]: "AM6",
  [LEFT]: "EX7",
  [RIGHT]: "EY8",
  [DETACHED]: "DT9",
};

export const h2d = { id: "printer-h2d", name: "H2D Workshop", model: "Bambu Lab H2D", offline: false };

/** An AMS attached to H2D Workshop. */
function ams(id: string, name: string, more: Partial<PlaceCard> = {}): PlaceCard {
  return place(id, name, {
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

/** One of H2D Workshop's external holders. */
const holder = (id: string, label: string, more: Partial<PlaceCard> = {}) =>
  place(id, `H2D Workshop ${label}`, { kind: "external", columns: null, rows: null, printer: h2d, label, ...more });

/** Thirteen spools, one more than a card lists one by one. */
const crowd = Array.from({ length: 13 }, (_, index) =>
  chip(`CRWD${"ABCDEFGHJKMNP"[index]}`, `Color ${index}`, index < 4 ? { filament: jayo, running_low: true } : {}),
);

/**
 * Shelf A is three columns by two rows, with a spool that has no spot yet; the cabinet is one
 * column of two rows; Rack C is too big to draw; then a dryer. H2D Workshop has an AMS and two
 * external holders, and an AMS HT unplugged from it keeps a spool.
 */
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
      columns: 1,
      rows: 2,
      dehumidifier: true,
      spools: [chip("P5TGH", "Charcoal", { filament: jayo, ...at(1, 1) })],
    }),
    place(RACK_C, "Rack C", { columns: 4, rows: 6, spools: crowd }),
    place(DRYER, "Sunlu dryer", { kind: "dryer", columns: null, rows: null, spools: [chip("M2FZC", "Cherry Red")] }),
    ams(AMS, "H2D Workshop A", {
      spools: [chip("K7Q2M", "Aqua Blue", { position: 2 }), chip("C3MWP", "Bambu Green", { position: 1 })],
    }),
    holder(LEFT, "External left"),
    holder(RIGHT, "External right", { spools: [chip("R7YDQ", "White")] }),
    ams(DETACHED, "H2D Workshop B", {
      unit_model: "AMS HT",
      positions: 1,
      attached: false,
      spools: [chip("F4JTZ", "Orange", { position: 1 })],
    }),
  ],
  not_placed: [],
};

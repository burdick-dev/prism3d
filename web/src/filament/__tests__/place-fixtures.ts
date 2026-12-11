// Places as the filament service answers them, for the Places and One place tests.

import type { Chip, PlaceCard, Places } from "../data/places";
import type { FilamentName } from "../data/spools";

const panchroma: FilamentName = {
  id: "panchroma-basic-pla",
  brand: "Panchroma",
  name: "Basic PLA",
  material: "PLA",
  diameters: [1.75],
};

const jayo: FilamentName = { id: "jayo-petg", brand: "JAYO", name: "PETG", material: "PETG", diameters: [1.75] };

export function chip(number: number, colour: string, more: Partial<Chip> = {}): Chip {
  return {
    id: `spool-${number}`,
    number,
    colour: { id: colour.toLowerCase(), name: colour, hex: "336699", hexes: [], transmission_distance: null },
    filament: panchroma,
    remaining_grams: 1000,
    starting_grams: 1000,
    running_low: false,
    ...more,
  };
}

export function place(id: string, name: string, more: Partial<PlaceCard> = {}): PlaceCard {
  return {
    id,
    name,
    kind: "shelf",
    parent_id: null,
    capacity: null,
    position: 0,
    printer_model: null,
    spools: [],
    ...more,
  };
}

export const SHELF_A = "0f6c2f6e-0000-4000-8000-00000000000a";
export const DRY_BOX = "0f6c2f6e-0000-4000-8000-00000000000b";
export const RACK_C = "0f6c2f6e-0000-4000-8000-00000000000c";
export const DRYER = "0f6c2f6e-0000-4000-8000-00000000000d";
export const PRINTER = "0f6c2f6e-0000-4000-8000-00000000000e";

/** Thirteen spools, one more than a card lists one by one. */
const crowd = Array.from({ length: 13 }, (_, index) =>
  chip(100 + index, `Colour ${index}`, index < 4 ? { filament: jayo, running_low: true } : {}),
);

export const places: Places = {
  places: [
    place(SHELF_A, "Shelf A", { capacity: 12, spools: [chip(4, "Black", { remaining_grams: 95, running_low: true })] }),
    place(DRY_BOX, "Dry box 1", { parent_id: SHELF_A, capacity: 4, spools: [chip(13, "Azure Blue")] }),
    place(RACK_C, "Rack C", { capacity: 150, spools: crowd }),
    place(DRYER, "Sunlu dryer", { kind: "dryer", capacity: 2, spools: [chip(21, "Cherry Red")] }),
    place(PRINTER, "H2D Workshop", {
      kind: "printer",
      printer_model: "Bambu Lab H2D",
      spools: [chip(12, "Aqua Blue")],
    }),
  ],
  not_placed: [],
};

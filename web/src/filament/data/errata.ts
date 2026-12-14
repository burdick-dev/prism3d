// Values a maker's sheet or store page states that the catalog held back (#222, Figma 337:3078):
// each one placed on a property gets a numbered footnote mark where that property is shown, and
// the notes, with any statement the catalog could not place, are listed under the data sheet.
// Nothing here renders.

import type { Erratum } from "./catalog";

/** A held-back value placed on a property, with its footnote's number. */
export type Note = { number: number; erratum: Erratum };

/** The filament's held-back values: those placed on a property, numbered in the catalog's order,
 * and the statements it could not place. */
export type HeldBack = { notes: Note[]; unplaced: Erratum[] };

export function heldBack(errata: Erratum[]): HeldBack {
  const placed = errata.filter((erratum) => erratum.property !== null);
  return {
    notes: placed.map((erratum, index) => ({ number: index + 1, erratum })),
    unplaced: errata.filter((erratum) => erratum.property === null),
  };
}

/** The print settings and material tiles, by the field the tile is recorded under; a held-back
 * value for any other property belongs to the data sheet. Drying's two halves share one tile. */
const tileFields: Record<string, string> = {
  nozzle: "nozzle",
  bed: "bed",
  chamber: "chamber",
  drying_temp: "drying",
  drying_hours: "drying",
  fan: "fan",
  max_flow: "max_flow",
  print_speed: "print_speed",
  enclosure: "enclosure",
  min_nozzle: "min_nozzle",
  density: "density",
  diameter_tolerance: "diameter_tolerance",
  shore_hardness: "shore_hardness",
};

/** The tile a held-back value is marked on, or `null` when it belongs to the data sheet. */
export const tileOf = (erratum: Erratum) => (erratum.property ? (tileFields[erratum.property] ?? null) : null);

/** The notes marked on each tile, by its field. */
export function notesByTile(held: HeldBack): Map<string, Note[]> {
  const byTile = new Map<string, Note[]>();
  for (const note of held.notes) {
    const field = tileOf(note.erratum);
    if (field) byTile.set(field, [...(byTile.get(field) ?? []), note]);
  }
  return byTile;
}

/** The notes for the data sheet: every one not marked on a tile. */
export const sheetNotes = (held: HeldBack) => held.notes.filter((note) => tileOf(note.erratum) === null);

const directions: Record<string, string> = { XY: "X-Y", Z: "Z" };

/** The value as the sheet states it, named: "Tensile modulus (Z) 1230 ± 1430 MPa", "Bed 160 °C".
 * Without a value, the property alone. */
export function stated(erratum: Erratum, name: (property: string) => string): string {
  const named = [
    name(erratum.property ?? ""),
    erratum.direction ? `(${directions[erratum.direction] ?? erratum.direction})` : null,
  ];
  const value =
    erratum.value === null
      ? null
      : [erratum.value, erratum.plus_minus !== null ? `± ${erratum.plus_minus}` : null, erratum.unit]
          .filter((part) => part !== null)
          .join(" ");
  return [...named, value].filter(Boolean).join(" ");
}

const kinds: Record<Erratum["kind"], string> = {
  failed_check: "It failed one of the catalog's checks",
  doubted: "The catalog doubts it",
  excluded_by_rule: "A catalog rule leaves it out",
};

/** Why the value was held back: "The catalog doubts it: it depends on its test piece…". */
export const why = (erratum: Erratum) => `${kinds[erratum.kind]}: ${erratum.reason}.`;

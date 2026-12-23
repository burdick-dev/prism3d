// What a maker's sheet states for a filament: the results the catalog took, and the values it held
// back (#222, Figma 337:3078). Each held-back value placed on a property gets a numbered footnote
// mark where that property is shown; the notes, with any statement the catalog could not place,
// are listed under the data sheet. Nothing here renders.

import type { Source } from "./catalog";

/** One result from the maker's data sheet, such as tensile strength along X-Y. */
export type Measurement = {
  property: string;
  /** "XY", "Z", or null when the sheet does not say. */
  direction: string | null;
  /** The one result; null when the sheet gives only a range or a bound. */
  value: number | null;
  plus_minus: number | null;
  /** The lowest, for a range or a lower bound such as "> 30". */
  low: number | null;
  /** The highest, for a range or an upper bound such as "< 35". */
  high: number | null;
  /** The sheet gives the value as approximate, such as "~1.24". */
  approximate: boolean;
  /** How the test pieces were made, for a result that depends on it; null when the sheet does not
   * say, or for a property of the plastic itself, such as density. */
  made: Made | null;
  unit: string;
  standard: string | null;
  /** The catalog this result came from; one filament's results can come from more than one. */
  source: Source;
};

/** How the pieces a result was measured on were made: printed, injection moulded, or printed then
 * annealed. */
export type Made = "printed" | "moulded" | "annealed";

/** A value a maker's sheet or store page states that the catalog held back (#222). */
export type Erratum = {
  /** The catalog that read the value. */
  source: Source;
  /** The sheet or page that states it. */
  url: string;
  /** Such as "tensile_modulus", or a print setting such as "bed"; null for a statement the
   * catalog could not place. */
  property: string | null;
  direction: string | null;
  value: number | null;
  plus_minus: number | null;
  unit: string | null;
  /** The sheet's own words, when the catalog kept them. */
  quote: string | null;
  /** Why it was held back, in the catalog's words. */
  reason: string;
  kind: "failed_check" | "doubted" | "excluded_by_rule" | SheetKind;
};

/** What befell a whole sheet: held back, or not fetched or read when last checked. Such an erratum
 * names no property. */
export type SheetKind = "sheet_held_back" | "not_fetched" | "not_read";

const sheetKinds: ReadonlySet<string> = new Set<SheetKind>(["sheet_held_back", "not_fetched", "not_read"]);

/** Whether the erratum is about the whole sheet rather than one value from it. */
export const ofSheet = (erratum: Erratum) => sheetKinds.has(erratum.kind);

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
  sheet_held_back: "The catalog holds back the whole sheet",
  not_fetched: "The catalog could not fetch the sheet",
  not_read: "The catalog could not read the sheet",
};

/** The catalog's reason for a sheet it could not fetch or read begins by saying so; the kind says it. */
const said = /^not (fetched|read): /;

/** Why the value was held back: "The catalog doubts it: it depends on its test piece…". */
export const why = (erratum: Erratum) =>
  `${kinds[erratum.kind]}: ${ofSheet(erratum) ? erratum.reason.replace(said, "") : erratum.reason}.`;

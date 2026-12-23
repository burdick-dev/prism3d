import type { Filament, Measurement } from "../data/catalog";
import type { Note } from "../data/errata";
import { NONE, resultAmount, sourceName } from "../data/format";

const names: Record<string, string> = {
  tensile_strength: "Tensile strength",
  tensile_modulus: "Tensile modulus",
  elongation_at_break: "Elongation at break",
  flexural_strength: "Flexural strength",
  flexural_modulus: "Flexural modulus",
  impact_strength: "Charpy impact",
  impact_strength_notched: "Charpy impact, notched",
  heat_deflection_045: "HDT at 0.45 MPa",
  heat_deflection_18: "HDT at 1.8 MPa",
  vicat_softening: "Vicat softening",
  melting_temperature: "Melting temperature",
  melt_flow_rate: "Melt flow rate",
  water_absorption: "Water absorption",
  drying_temp: "Drying temperature",
  drying_hours: "Drying time",
  max_flow: "Max flow",
  min_nozzle: "Min nozzle",
  diameter_tolerance: "Diameter tolerance",
};

export function propertyName(property: string): string {
  const known = names[property];
  if (known) return known;
  const words = property.replaceAll("_", " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

const madeNotes: Partial<Record<NonNullable<Measurement["made"]>, string>> = {
  moulded: " (moulded)",
  annealed: " (annealed)",
};

export const reading = (measurement: Measurement | undefined) =>
  measurement
    ? `${resultAmount(measurement)} ${measurement.unit.replace(/m2$/, "m²")}${measurement.made ? (madeNotes[measurement.made] ?? "") : ""}`
    : NONE;

type Cell = "xy" | "z" | "name";

export type Row = {
  property: string;
  xy?: Measurement;
  z?: Measurement;
  value?: Measurement;
  notes: Partial<Record<Cell, Note[]>>;
  /** The unit a row with only held-back values would read in. */
  unit?: string | null;
};

const cellOf = (direction: string | null): Cell => (direction === "XY" ? "xy" : direction === "Z" ? "z" : "name");

function addResult(row: Row, measurement: Measurement) {
  if (measurement.direction === "XY") row.xy ??= measurement;
  else if (measurement.direction === "Z") row.z ??= measurement;
  else row.value ??= measurement;
}

function addNote(row: Row, note: Note) {
  const cell = cellOf(note.erratum.direction);
  row.notes[cell] = [...(row.notes[cell] ?? []), note];
  row.unit ??= note.erratum.unit;
}

/** Held-back directions decide only when a row has no result of its own. */
const directed = (row: Row) =>
  row.xy !== undefined ||
  row.z !== undefined ||
  (row.value === undefined && (row.notes.xy !== undefined || row.notes.z !== undefined));
const isThermal = (row: Row) => (row.value?.unit ?? row.unit) === "°C";

/** Each group preserves sheet order, with rows for held-back-only results at the end. */
export function groups(datasheet: readonly Measurement[], notes: readonly Note[] = []) {
  const rows = new Map<string, Row>();
  const rowOf = (property: string) => {
    const row = rows.get(property) ?? { property, notes: {} };
    rows.set(property, row);
    return row;
  };
  for (const measurement of datasheet) addResult(rowOf(measurement.property), measurement);
  for (const note of notes) if (note.erratum.property !== null) addNote(rowOf(note.erratum.property), note);
  const all = [...rows.values()];
  const undirected = all.filter((row) => !directed(row));
  return {
    mechanical: all.filter(directed),
    thermal: undirected.filter(isThermal),
    other: undirected.filter((row) => !isThermal(row)),
  };
}

export type SheetFilament = Pick<Filament, "datasheet" | "data_sheet_url" | "safety_sheet_url"> & {
  brand: { name: string };
};

export function resultsFrom(filament: SheetFilament): string | null {
  const sources = [...new Set(filament.datasheet.map((measurement) => measurement.source))];
  if (sources.length === 0) return null;
  const brand = filament.brand.name;
  if (sources.every((source) => source === "maker")) return `From ${brand}'s own technical data sheet`;
  return `From ${brand}'s technical data sheet · ${sources.map(sourceName).join(" and ")}`;
}

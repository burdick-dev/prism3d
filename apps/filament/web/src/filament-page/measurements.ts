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

const materialProperties = new Set([
  "density",
  "melt_flow_rate",
  "glass_transition",
  "crystallization_temperature",
  "melting_temperature",
  "water_absorption",
]);

export const specimenOf = (result: Measurement) =>
  result.made ?? (materialProperties.has(result.property) ? null : "unspecified");

export const measurementUnit = (unit: string) => unit.replace(/m2$/, "m²").replace(/cm3$/, "cm³");

export const measurementValue = (result: Measurement) => `${resultAmount(result)} ${measurementUnit(result.unit)}`;

export function reading(measurement: Measurement | undefined) {
  if (!measurement) return NONE;
  const { made } = measurement;
  return `${measurementValue(measurement)}${made === "moulded" || made === "annealed" ? ` (${made})` : ""}`;
}

type Direction = "xy" | "z";
type Cell = Direction | "other";

export type Row = {
  property: string;
  results: Record<Cell, Measurement[]>;
  notes: Partial<Record<Direction | "name", Note[]>>;
  /** The unit a row with only held-back values would read in. */
  unit?: string | null;
};

const columnOf = (direction: string | null): Direction | null =>
  direction === "XY" ? "xy" : direction === "Z" ? "z" : null;

function addResult(row: Row, measurement: Measurement) {
  const column = measurement.made === "printed" ? columnOf(measurement.direction) : null;
  row.results[column ?? "other"].push(measurement);
}

function addNote(row: Row, note: Note) {
  const cell = columnOf(note.erratum.direction) ?? "name";
  row.notes[cell] = [...(row.notes[cell] ?? []), note];
  row.unit ??= note.erratum.unit;
}

/** Held-back directions decide only when a row has no result of its own. */
export const hasPrintedColumns = (row: Row) =>
  row.results.xy.length > 0 ||
  row.results.z.length > 0 ||
  (row.results.other.length === 0 && (row.notes.xy !== undefined || row.notes.z !== undefined));

function groupOf(row: Row) {
  if (hasPrintedColumns(row)) return "mechanical";
  if ((row.results.other[0]?.unit ?? row.unit) === "°C") return "thermal";
  return row.results.other.some((result) => specimenOf(result) !== null) ? "mechanical" : "other";
}

/** Each group preserves sheet order, with rows for held-back-only results at the end. */
export function groups(datasheet: readonly Measurement[], notes: readonly Note[] = []) {
  const rows = new Map<string, Row>();
  const rowOf = (property: string) => {
    const row = rows.get(property) ?? { property, results: { xy: [], z: [], other: [] }, notes: {} };
    rows.set(property, row);
    return row;
  };
  for (const measurement of datasheet) addResult(rowOf(measurement.property), measurement);
  for (const note of notes) if (note.erratum.property !== null) addNote(rowOf(note.erratum.property), note);
  const grouped: Record<ReturnType<typeof groupOf>, Row[]> = { mechanical: [], thermal: [], other: [] };
  for (const row of rows.values()) grouped[groupOf(row)].push(row);
  return grouped;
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

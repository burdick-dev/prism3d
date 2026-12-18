import type { Filament, Measurement } from "../data/catalog";
import { type HeldBack, type Note, sheetNotes } from "../data/errata";
import { NONE, resultAmount, sourceName } from "../data/format";
import { HeldBackList, Marks } from "./errata";
import "./datasheet.css";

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

/** A data sheet property's name: "tensile_strength" → "Tensile strength". */
export function propertyName(property: string): string {
  const known = names[property];
  if (known) return known;
  const words = property.replaceAll("_", " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** How a result's pieces were made, when that is not the printed parts a person makes. */
const madeNotes: Partial<Record<NonNullable<Measurement["made"]>, string>> = {
  moulded: " (moulded)",
  annealed: " (annealed)",
};

/** A result with its unit: "52 MPa", "4.2 kJ/m²", "30–36 MPa", "~1.24 g/cm³", "≥ 30 kJ/m²", and how
 * its pieces were made when they were moulded or annealed: "52 MPa (moulded)". */
export const reading = (measurement: Measurement | undefined) =>
  measurement
    ? `${resultAmount(measurement)} ${measurement.unit.replace(/m2$/, "m²")}${measurement.made ? (madeNotes[measurement.made] ?? "") : ""}`
    : NONE;

/** Where on a row a held-back value is marked: its X-Y or Z result, or its name. */
type Cell = "xy" | "z" | "name";

/** A property and its results, X-Y and Z for a printed part, or one value; with the notes of the
 * values held back from it, by where they are marked. */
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

/** Puts a result in its row's X-Y, Z or one-value slot, keeping the first of each. */
function addResult(row: Row, measurement: Measurement) {
  if (measurement.direction === "XY") row.xy ??= measurement;
  else if (measurement.direction === "Z") row.z ??= measurement;
  else row.value ??= measurement;
}

/** Puts a held-back value's note where its row marks it. */
function addNote(row: Row, note: Note) {
  const cell = cellOf(note.erratum.direction);
  row.notes[cell] = [...(row.notes[cell] ?? []), note];
  row.unit ??= note.erratum.unit;
}

/** A row is directed by its results; held-back directions decide only for a row without a result
 * of its own, so an undirected result keeps its place and its value. */
const directed = (row: Row) =>
  row.value === undefined ? hasDirection(row) : row.xy !== undefined || row.z !== undefined;
const hasDirection = (row: Row) => [row.xy, row.z, row.notes.xy, row.notes.z].some((cell) => cell !== undefined);
const isThermal = (row: Row) => (row.value?.unit ?? row.unit) === "°C";

/**
 * The data sheet in three groups: mechanical results measured along X-Y and Z, thermal results
 * in °C, and the rest. Each keeps the sheet's order. A property with only held-back values has a
 * row of its own after the results, to carry its marks.
 */
export function groups(
  datasheet: Measurement[],
  notes: Note[] = [],
): { mechanical: Row[]; thermal: Row[]; other: Row[] } {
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

/**
 * Where the results came from: "From Polymaker's own technical data sheet" when every result is
 * the maker's own, otherwise the catalogs that copied them, in the order the results come.
 */
export function resultsFrom(filament: SheetFilament): string | null {
  const sources = [...new Set(filament.datasheet.map((measurement) => measurement.source))];
  if (sources.length === 0) return null;
  const brand = filament.brand.name;
  if (sources.every((source) => source === "maker")) return `From ${brand}'s own technical data sheet`;
  return `From ${brand}'s technical data sheet · ${sources.map(sourceName).join(" and ")}`;
}

/** What the data sheet card shows of a filament: its results, its maker and its sheet links. */
export type SheetFilament = Pick<Filament, "datasheet" | "data_sheet_url" | "safety_sheet_url"> & {
  brand: { name: string };
};

/** The data and safety sheets the filament links to. */
const sheetsOf = (filament: SheetFilament) =>
  [
    { label: "Data sheet", url: filament.data_sheet_url },
    { label: "Safety sheet", url: filament.safety_sheet_url },
  ].filter((sheet): sheet is { label: string; url: string } => sheet.url !== null);

const NO_HELD_BACK: HeldBack = { notes: [], unplaced: [] };

/** The maker's data sheet results, with links to the data and safety sheets (Figma 175:3637),
 * and the values the catalog held back from the sheets (Figma 337:3078). */
export function Datasheet({ filament, held = NO_HELD_BACK }: { filament: SheetFilament; held?: HeldBack }) {
  const { mechanical, thermal, other } = groups(filament.datasheet, sheetNotes(held));
  const sheets = sheetsOf(filament);
  const tables = mechanical.length + thermal.length + other.length > 0;
  if (!tables && sheets.length === 0 && held.notes.length + held.unplaced.length === 0) return null;
  const from = resultsFrom(filament);
  return (
    <section className="filament-panel datasheet" aria-labelledby="datasheet-title">
      <header className="datasheet-head">
        <h2 id="datasheet-title">Datasheet</h2>
        {from ? <p>{from}</p> : null}
        {sheets.map((sheet) => (
          <a key={sheet.label} className="pill secondary" href={sheet.url} rel="noreferrer" target="_blank">
            {sheet.label}
          </a>
        ))}
      </header>
      {tables ? (
        <div className="datasheet-groups">
          {mechanical.length ? (
            <table className="mechanical">
              <thead>
                <tr>
                  <th scope="col">Mechanical</th>
                  <th scope="col">X-Y</th>
                  <th scope="col">Z</th>
                </tr>
              </thead>
              <tbody>
                {mechanical.map((row) => (
                  <tr key={row.property}>
                    <RowName row={row} />
                    <td>
                      {reading(row.xy)}
                      <Marks notes={row.notes.xy} name={propertyName} />
                    </td>
                    <td>
                      {reading(row.z)}
                      <Marks notes={row.notes.z} name={propertyName} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          ) : null}
          <Group title="Thermal" rows={thermal} />
          <Group title="Other" rows={other} />
        </div>
      ) : null}
      <HeldBackList held={held} name={propertyName} />
    </section>
  );
}

function Group({ title, rows }: { title: string; rows: Row[] }) {
  if (rows.length === 0) return null;
  return (
    <table>
      <thead>
        <tr>
          <th scope="col" colSpan={2}>
            {title}
          </th>
        </tr>
      </thead>
      <tbody>
        {rows.map((row) => (
          <tr key={row.property}>
            <RowName row={row} />
            <td>
              {reading(row.value)}
              <Marks notes={[...(row.notes.xy ?? []), ...(row.notes.z ?? [])]} name={propertyName} />
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** A row's property, with the marks of values held back from it in no one direction. */
function RowName({ row }: { row: Row }) {
  return (
    <th scope="row">
      {propertyName(row.property)}
      <Marks notes={row.notes.name} name={propertyName} />
    </th>
  );
}

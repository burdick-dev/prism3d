import type { Filament, Measurement } from "../data/catalog";
import { NONE, sourceName } from "../data/format";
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
};

/** A data sheet property's name: "tensile_strength" → "Tensile strength". */
export function propertyName(property: string): string {
  const known = names[property];
  if (known) return known;
  const words = property.replaceAll("_", " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** A result with its unit: "52 MPa", "4.2 kJ/m²". */
export const reading = (measurement: Measurement | undefined) =>
  measurement ? `${measurement.value} ${measurement.unit.replace(/m2$/, "m²")}` : NONE;

/** A property and its results, X-Y and Z for a printed part, or one value. */
export type Row = { property: string; xy?: Measurement; z?: Measurement; value?: Measurement };

/**
 * The data sheet in three groups: mechanical results measured along X-Y and Z, thermal results
 * in °C, and the rest. Each keeps the sheet's order.
 */
export function groups(datasheet: Measurement[]): { mechanical: Row[]; thermal: Row[]; other: Row[] } {
  const rows = new Map<string, Row>();
  for (const measurement of datasheet) {
    const row = rows.get(measurement.property) ?? { property: measurement.property };
    if (measurement.direction === "XY") row.xy ??= measurement;
    else if (measurement.direction === "Z") row.z ??= measurement;
    else row.value ??= measurement;
    rows.set(measurement.property, row);
  }
  const all = [...rows.values()];
  const directed = (row: Row) => row.xy !== undefined || row.z !== undefined;
  return {
    mechanical: all.filter(directed),
    thermal: all.filter((row) => !directed(row) && row.value?.unit === "°C"),
    other: all.filter((row) => !directed(row) && row.value?.unit !== "°C"),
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

/** The maker's data sheet results, with links to the data and safety sheets (Figma 175:3637). */
export function Datasheet({ filament }: { filament: SheetFilament }) {
  const { mechanical, thermal, other } = groups(filament.datasheet);
  const sheets = [
    { label: "Data sheet", url: filament.data_sheet_url },
    { label: "Safety sheet", url: filament.safety_sheet_url },
  ].filter((sheet): sheet is { label: string; url: string } => sheet.url !== null);
  if (filament.datasheet.length === 0 && sheets.length === 0) return null;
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
      {filament.datasheet.length ? (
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
                    <th scope="row">{propertyName(row.property)}</th>
                    <td>{reading(row.xy)}</td>
                    <td>{reading(row.z)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          ) : null}
          <Group title="Thermal" rows={thermal} />
          <Group title="Other" rows={other} />
        </div>
      ) : null}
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
            <th scope="row">{propertyName(row.property)}</th>
            <td>{reading(row.value)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

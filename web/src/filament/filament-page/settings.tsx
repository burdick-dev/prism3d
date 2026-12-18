import type { ReactNode } from "react";
import type { Filament, Range, SizeSummary, Source, Sources, Spool, StoreLink } from "../data/catalog";
import type { Note } from "../data/errata";
import type { TypeProperty } from "../data/filament-type";
import { amount, hardnessOf, NONE, rangeOf, sourceLine, sourceName, toleranceOf, weight } from "../data/format";
import { propertyName, reading } from "./datasheet";
import { Marks } from "./errata";
import { type FromType, sourcesOf, type Typed, typed, typedDrying, typedEnclosure } from "./typed";

/** A setting, its value, and the field its catalog is recorded under (Figma 175:3339); with what
 * the filament's type says of it (Figma 337:3078). A data sheet's result names its catalog itself,
 * in `source`. */
export type Tile = { field: string; label: string; source?: Source } & Typed;

const range = (unit: string) => (value: Range) => rangeOf(value, unit);

/** Every print setting, in the design's order. A setting neither the filament nor its type has
 * reads as an em dash. */
export function printTiles(filament: Filament): Tile[] {
  const { type } = filament;
  const ranged = (property: TypeProperty, value: Range, unit: string, notNeeded?: string) =>
    typed(type, property, value, rangeOf(value, unit), range(unit), notNeeded);
  return [
    { field: "nozzle", label: "Nozzle", ...ranged("nozzle", filament.nozzle, "°C") },
    { field: "bed", label: "Bed", ...ranged("bed", filament.bed, "°C") },
    { field: "chamber", label: "Chamber", ...ranged("chamber", filament.chamber, "°C", "Not needed") },
    { field: "drying", label: "Dry", ...typedDrying(type, filament.drying) },
    { field: "fan", label: "Fan", value: rangeOf(filament.fan, "%") },
    { field: "max_flow", label: "Max flow", value: amount(filament.max_flow, "mm³/s") },
    { field: "print_speed", label: "Print speed", ...ranged("print_speed", filament.print_speed, "mm/s") },
    { field: "enclosure", label: "Enclosure", ...typedEnclosure(type, filament.enclosure) },
    { field: "min_nozzle", label: "Min nozzle", value: amount(filament.min_nozzle, "mm") },
  ];
}

/** A temperature the plastic changes at, from the data sheet or else the type. A type whose plastic
 * has none, such as ABS's melting point, reads "None". */
function thermalTile(filament: Filament, field: "glass_transition" | "melting_temperature", label: string): Tile {
  const result = filament.datasheet.find((measurement) => measurement.property === field);
  const raw = result && result.value === null ? { min: result.low, max: result.high } : (result?.value ?? null);
  const value = typed(filament.type, field, raw, reading(result), range("°C"), "None");
  return { field, label, ...value, ...(result ? { source: result.source } : {}) };
}

/** The filament's material properties. */
export function materialTiles(filament: Filament): Tile[] {
  const density = amount(filament.density, "g/cm³");
  return [
    {
      field: "density",
      label: "Density",
      ...typed(filament.type, "density", filament.density, density, range("g/cm³")),
    },
    thermalTile(filament, "glass_transition", "Glass transition"),
    thermalTile(filament, "melting_temperature", "Melting point"),
    { field: "diameter_tolerance", label: "Diameter", value: toleranceOf(filament.diameter_tolerance) },
    { field: "shore_hardness", label: "Shore hardness", value: hardnessOf(filament.shore_hardness) },
  ];
}

/** "example.com" from a page's address, to name the page a type's default is from. */
const host = (url: string) => {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return url;
  }
};

/** One source: a catalog's name, or a default's, "Hours: Default for PLA · example.com ↗". */
function TypeSource({ from }: { from: FromType }) {
  return (
    <>
      {from.part ? `${from.part}: ` : ""}
      {from.text}
      {from.url ? (
        <>
          {" · "}
          <a href={from.url} rel="noreferrer" target="_blank">
            {host(from.url)} ↗
          </a>
        </>
      ) : null}
    </>
  );
}

/** The catalog a tile's own value came from, or that no catalog has it. */
function ownSource(tile: Tile, sources: Sources): string {
  if (tile.source) return sourceName(tile.source);
  return tile.value === NONE ? "No catalog has it" : sourceLine(sources, tile.field);
}

/** Where a tile's value came from: its catalog, its type with the table's page, or both. */
function TileSource({ tile, sources }: { tile: Tile; sources: Sources }) {
  return (
    <dd className="source">
      {sourcesOf(tile, ownSource(tile, sources)).map((from, index) => (
        <span key={`${from.part}${from.text}`}>
          {index ? " · " : ""}
          <TypeSource from={from} />
        </span>
      ))}
    </dd>
  );
}

/** A tile's outline: dashed for a value from its type, amber for an unusual one, which wins. */
const tileClass = (tile: Tile) =>
  [tile.fromType ? "from-type" : "", tile.unusual ? "unusual" : ""].filter(Boolean).join(" ") || undefined;

type TilesProps = {
  id: string;
  title: string;
  note?: string;
  tiles: Tile[];
  sources: Sources;
  /** The notes of values held back from each tile, by its field. */
  notes?: Map<string, Note[]>;
  children?: ReactNode;
};

/** A card of setting tiles, two to a row, each naming the catalog its value came from. */
export function Tiles({ id, title, note, tiles, sources, notes, children }: TilesProps) {
  return (
    <section className="filament-panel" aria-labelledby={id}>
      <header className="panel-head">
        <h2 id={id}>{title}</h2>
        {note ? <p>{note}</p> : null}
      </header>
      <dl className="setting-tiles">
        {tiles.map((tile) => (
          <div key={tile.field} className={tileClass(tile)}>
            <dt>{tile.label}</dt>
            <dd className="value">
              {tile.value}
              <Marks notes={notes?.get(tile.field)} name={propertyName} />
            </dd>
            <TileSource tile={tile} sources={sources} />
            {tile.unusual ? <dd className="warning">⚠ {tile.unusual}</dd> : null}
          </div>
        ))}
      </dl>
      {children}
    </section>
  );
}

/** "200 × 67 mm, 53 mm hole". */
export const spoolSize = (spool: Spool) =>
  `${spool.outer_diameter} × ${spool.width} mm, ${spool.hole_diameter} mm hole`;

/** What is known about a size's spool, each with its catalog: "Empty spool 145 g · Open Filament DB". */
export function sizeNotes(size: SizeSummary): string {
  const from = (field: string) => {
    const source = size.sources[field];
    return source ? ` · ${sourceName(source)}` : "";
  };
  const notes: string[] = [];
  if (size.empty_spool_weight !== null) {
    notes.push(`Empty spool ${weight(size.empty_spool_weight)}${from("empty_spool_weight")}`);
  }
  if (size.spool) notes.push(`${spoolSize(size.spool)}${from("spool")}`);
  return notes.join(" · ");
}

/** "1 kg spool", "1 kg refill", with the diameter when the filament comes in more than one. */
export const sizeName = (size: { weight: number; refill: boolean; diameter: number }, several: boolean) =>
  `${weight(size.weight)} ${size.refill ? "refill" : "spool"}${several ? ` · ${size.diameter} mm` : ""}`;

/** The sizes the filament is sold in, its empty spool, and where to buy each. */
export function Sizes({ filament }: { filament: Filament }) {
  if (filament.sizes.length === 0) return null;
  const several = filament.diameters.length > 1;
  return (
    <section className="filament-panel sizes" aria-labelledby="sizes-title">
      <h2 id="sizes-title">Sizes</h2>
      <ul>
        {filament.sizes.map((size) => {
          const notes = sizeNotes(size);
          return (
            <li key={`${size.weight}-${size.diameter}-${size.refill}`}>
              <div>
                <p className="name">{sizeName(size, several)}</p>
                {notes ? <p className="notes">{notes}</p> : null}
              </div>
              <div className="stores">
                {storesFor(filament, size).map((store) => (
                  <a key={store.store} className="buy" href={store.url} rel="noreferrer" target="_blank">
                    Buy at {store.store} ↗
                  </a>
                ))}
              </div>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/** A link for each store selling the size, from the first color that names it there. */
export function storesFor(filament: Filament, size: SizeSummary): StoreLink[] {
  const links = new Map<string, StoreLink>();
  for (const color of filament.colors) {
    for (const offered of color.sizes) {
      const same =
        offered.weight === size.weight && offered.diameter === size.diameter && offered.refill === size.refill;
      if (!same) continue;
      for (const store of offered.stores) {
        if (size.stores.includes(store.store) && !links.has(store.store)) links.set(store.store, store);
      }
    }
  }
  return [...links.values()];
}

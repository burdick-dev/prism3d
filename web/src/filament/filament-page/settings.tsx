import type { ReactNode } from "react";
import type { Filament, SizeSummary, Sources, Spool, StoreLink } from "../data/catalog";
import {
  amount,
  dryingOf,
  enclosureOf,
  hardnessOf,
  NONE,
  rangeOf,
  sourceLine,
  sourceName,
  toleranceOf,
  weight,
} from "../data/format";

/** A setting, its value, and the field its catalog is recorded under (Figma 175:3339). */
export type Tile = { field: string; label: string; value: string };

/** Every print setting, in the design's order. A setting no catalog has reads as an em dash. */
export function printTiles(filament: Filament): Tile[] {
  return [
    { field: "nozzle", label: "Nozzle", value: rangeOf(filament.nozzle, "°C") },
    { field: "bed", label: "Bed", value: rangeOf(filament.bed, "°C") },
    { field: "chamber", label: "Chamber", value: rangeOf(filament.chamber, "°C") },
    { field: "drying", label: "Dry", value: dryingOf(filament.drying) },
    { field: "fan", label: "Fan", value: rangeOf(filament.fan, "%") },
    { field: "max_flow", label: "Max flow", value: amount(filament.max_flow, "mm³/s") },
    { field: "print_speed", label: "Print speed", value: rangeOf(filament.print_speed, "mm/s") },
    { field: "enclosure", label: "Enclosure", value: enclosureOf(filament.enclosure) },
    { field: "min_nozzle", label: "Min nozzle", value: amount(filament.min_nozzle, "mm") },
  ];
}

/** The filament's material properties. */
export function materialTiles(filament: Filament): Tile[] {
  return [
    { field: "density", label: "Density", value: amount(filament.density, "g/cm³") },
    { field: "diameter_tolerance", label: "Diameter", value: toleranceOf(filament.diameter_tolerance) },
    { field: "shore_hardness", label: "Shore hardness", value: hardnessOf(filament.shore_hardness) },
  ];
}

type TilesProps = { id: string; title: string; note?: string; tiles: Tile[]; sources: Sources; children?: ReactNode };

/** A card of setting tiles, two to a row, each naming the catalog its value came from. */
export function Tiles({ id, title, note, tiles, sources, children }: TilesProps) {
  return (
    <section className="filament-panel" aria-labelledby={id}>
      <header className="panel-head">
        <h2 id={id}>{title}</h2>
        {note ? <p>{note}</p> : null}
      </header>
      <dl className="setting-tiles">
        {tiles.map((tile) => (
          <div key={tile.field}>
            <dt>{tile.label}</dt>
            <dd className="value">{tile.value}</dd>
            <dd className="source">{tile.value === NONE ? "No catalog has it" : sourceLine(sources, tile.field)}</dd>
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

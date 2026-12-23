import { html, nothing, type TemplateResult } from "lit";
import type { Filament, Range, SizeSummary, Source, Sources, Spool, StoreLink } from "../data/catalog";
import type { Note } from "../data/errata";
import type { TypeProperty } from "../data/filament-type";
import { amount, hardnessOf, NONE, rangeOf, sourceLine, sourceName, toleranceOf, weight } from "../data/format";
import { marks } from "./errata";
import { reading } from "./measurements";
import { type FromType, sourcesOf, type Typed, typed, typedDrying, typedEnclosure } from "./typed";

type Tile = { field: string; label: string; source?: Source } & Typed;
const range = (unit: string) => (value: Range) => rangeOf(value, unit);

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

function thermalTile(filament: Filament, field: "glass_transition" | "melting_temperature", label: string): Tile {
  const result = filament.datasheet.find((measurement) => measurement.property === field);
  const raw = result && result.value === null ? { min: result.low, max: result.high } : (result?.value ?? null);
  const value = typed(filament.type, field, raw, reading(result), range("°C"), "None");
  return { field, label, ...value, ...(result ? { source: result.source } : {}) };
}

export function materialTiles(filament: Filament): Tile[] {
  return [
    {
      field: "density",
      label: "Density",
      ...typed(filament.type, "density", filament.density, amount(filament.density, "g/cm³"), range("g/cm³")),
    },
    thermalTile(filament, "glass_transition", "Glass transition"),
    thermalTile(filament, "melting_temperature", "Melting point"),
    { field: "diameter_tolerance", label: "Diameter", value: toleranceOf(filament.diameter_tolerance) },
    { field: "shore_hardness", label: "Shore hardness", value: hardnessOf(filament.shore_hardness) },
  ];
}

const host = (url: string) => {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return url;
  }
};

const typeSource = (from: FromType, scope: string) =>
  html`${from.part ? `${from.part}: ` : ""}${from.text}${
    from.url
      ? html` · <a class=${`${scope}-source-link`}
    href=${from.url} rel="noreferrer" target="_blank">${host(from.url)} ↗</a>`
      : nothing
  }`;

function ownSource(tile: Tile, sources: Sources): string {
  if (tile.source) return sourceName(tile.source);
  return tile.value === NONE ? "No catalog has it" : sourceLine(sources, tile.field);
}

type Tiles = {
  id: string;
  title: string;
  scope: string;
  tiles: readonly Tile[];
  sources: Sources;
  note?: string;
  errata?: { notes: Map<string, Note[]>; sheetId: string };
  extra?: TemplateResult;
};

export function panelHead(id: string, title: string, scope: string, note?: string) {
  return html`<header class=${`panel-head ${scope}-panel-head`}>
    <h2 class=${`${scope}-panel-title ${scope}-panel-heading`} id=${id}>${title}</h2>
    ${note ? html`<p class=${`${scope}-panel-note`}>${note}</p>` : nothing}
  </header>`;
}

export function tiles({ id, title, scope, note, tiles, sources, errata, extra }: Tiles) {
  return html`<section class=${`filament-panel ${scope}-panel`} aria-labelledby=${id}>
    ${panelHead(id, title, scope, note)}
    <dl class=${`setting-tiles ${scope}-tiles`}>
      ${tiles.map(
        (
          tile,
        ) => html`<div class=${`${scope}-tile${tile.fromType ? " from-type" : ""}${tile.unusual ? " unusual" : ""}`}>
        <dt class=${`${scope}-tile-label`}>${tile.label}</dt>
        <dd class=${`value ${scope}-tile-value`}>${tile.value}${errata ? marks(errata.notes.get(tile.field), scope, errata.sheetId, tile.field) : nothing}</dd>
        <dd class=${`source ${scope}-tile-source`}>
          ${sourcesOf(tile, ownSource(tile, sources)).map((from, index) => html`<span>${index ? " · " : ""}${typeSource(from, scope)}</span>`)}
        </dd>
        ${tile.unusual ? html`<dd class=${`warning ${scope}-tile-warning`}>⚠ ${tile.unusual}</dd>` : nothing}
      </div>`,
      )}
    </dl>
    ${extra ?? nothing}
  </section>`;
}

export const spoolSize = (spool: Spool) =>
  `${spool.outer_diameter} × ${spool.width} mm, ${spool.hole_diameter} mm hole`;

export function sizeNotes(size: SizeSummary): string {
  const from = (field: string) => {
    const source = size.sources[field];
    return source ? ` · ${sourceName(source)}` : "";
  };
  const notes: string[] = [];
  if (size.empty_spool_weight !== null)
    notes.push(`Empty spool ${weight(size.empty_spool_weight)}${from("empty_spool_weight")}`);
  if (size.spool) notes.push(`${spoolSize(size.spool)}${from("spool")}`);
  return notes.join(" · ");
}

export const sizeName = (size: { weight: number; refill: boolean; diameter: number }, several: boolean) =>
  `${weight(size.weight)} ${size.refill ? "refill" : "spool"}${several ? ` · ${size.diameter} mm` : ""}`;

export function storeLinks(stores: readonly StoreLink[], scope: string) {
  return stores.map(
    (store) => html`<a class=${`buy ${scope}-store-link`} href=${store.url} rel="noreferrer" target="_blank">
    Buy at ${store.store} ↗</a>`,
  );
}

export function sizes(filament: Filament, id: string) {
  if (!filament.sizes.length) return nothing;
  const several = filament.diameters.length > 1;
  return html`<section class="filament-panel sizes filament-filament-detail-panel filament-filament-detail-sizes" aria-labelledby=${id}>
    <h2 id=${id} class="filament-filament-detail-panel-title">Sizes</h2>
    <ul class="filament-filament-detail-size-list">
      ${filament.sizes.map((size) => {
        const notes = sizeNotes(size);
        return html`<li class="filament-filament-detail-size">
          <div class="filament-filament-detail-size-description">
            <p class="name filament-filament-detail-name">${sizeName(size, several)}</p>
            ${notes ? html`<p class="notes filament-filament-detail-notes">${notes}</p>` : nothing}
          </div>
          <div class="stores filament-filament-detail-stores">${storeLinks(storesFor(filament, size), "filament-filament-detail")}</div>
        </li>`;
      })}
    </ul>
  </section>`;
}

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

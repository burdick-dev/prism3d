// Places as the filament service answers them (/api/filament/places, #123 step 5.4), and how the
// Places page reads them. Nothing here renders.

import { read } from "./catalog";
import { shortDay } from "./drying";
import { counted, grams } from "./format";
import { send } from "./spool-changes";
import type { FilamentName, Group, Shelf, Spool, SpoolColor } from "./spools";

/** A spool as a place card shows it. */
export type Chip = {
  id: string;
  number: number;
  color: SpoolColor | null;
  filament: FilamentName | null;
  remaining_grams: number;
  starting_grams: number;
  running_low: boolean;
};

export type StoredKind = "shelf" | "dryer";

export type PlaceCard = {
  id: string;
  name: string;
  kind: StoredKind | "printer";
  /** The storage a box sits inside. */
  parent_id: string | null;
  capacity: number | null;
  position: number;
  printer_model: string | null;
  /** For a dryer, when its latest drying run started. */
  last_dried: string | null;
  spools: Chip[];
};

export type Places = { places: PlaceCard[]; not_placed: Chip[] };

export type OnePlace = {
  place: {
    id: string;
    name: string;
    kind: PlaceCard["kind"];
    path: string;
    capacity: number | null;
    last_dried: string | null;
  };
  shelf: Shelf;
};

/** What Add a place and Edit place send. */
export type PlaceForm = { name: string; kind?: StoredKind; parent_id: string | null; capacity: number | null };

export const getPlaces = () => read<Places>("/api/filament/places");

export const getPlace = (id: string) => read<OnePlace>(`/api/filament/places/${encodeURIComponent(id)}`);

export const addPlace = (form: PlaceForm) => send<{ id: string }>("POST", "/api/filament/places", form);

export const editPlace = (id: string, form: PlaceForm) =>
  send<{ id: string }>("PATCH", `/api/filament/places/${encodeURIComponent(id)}`, form);

export const deletePlace = (id: string) => send<null>("DELETE", `/api/filament/places/${encodeURIComponent(id)}`);

export const orderPlaces = (ids: string[]) => send<null>("PUT", "/api/filament/places/order", { ids });

/** Moves the spool; `placeId` null takes it out of every place. */
export const moveSpool = (number: number, placeId: string | null) =>
  send<Spool>("PUT", `/api/filament/spools/${number}/place`, { place_id: placeId });

export const returnSpool = (number: number) => send<Spool>("POST", `/api/filament/spools/${number}/return`);

/** Storage in your order with the boxes inside each, dryers among them; then the printers. */
export type Layout = {
  storage: { place: PlaceCard; boxes: PlaceCard[] }[];
  printers: PlaceCard[];
};

export function layout(places: PlaceCard[]): Layout {
  const boxes = (parent: string) => places.filter((place) => place.parent_id === parent);
  return {
    storage: places
      .filter((place) => place.kind !== "printer" && place.parent_id === null)
      .map((place) => ({ place, boxes: boxes(place.id) })),
    printers: places.filter((place) => place.kind === "printer"),
  };
}

/** Above this many spools a card shows them by material instead of one by one. */
export const CROWDED = 12;

/**
 * "2 spools · holds 12", "Dryer · 2 spools · holds 2 · last dried 8 Dec", "Bambu Lab H2D · 2
 * spools".
 */
export function placeSummary(place: PlaceCard, spools: Chip[]): string {
  const parts = [counted(spools.length, "spool", "spools")];
  if (place.kind === "dryer") parts.unshift("Dryer");
  if (place.kind === "printer" && place.printer_model) parts.unshift(place.printer_model);
  const low = spools.filter((spool) => spool.running_low).length;
  if (spools.length > CROWDED && low > 0) parts.push(`${low} running low`);
  if (place.capacity !== null) parts.push(`holds ${place.capacity}`);
  if (place.last_dried) parts.push(`last dried ${shortDay(place.last_dried)}`);
  return parts.join(" · ");
}

/** "#13 Azure Blue" and "Panchroma Basic PLA · 1000 g", as a chip reads. */
export function chipText(chip: Chip): { title: string; detail: string } {
  const filament = chip.filament ? `${chip.filament.brand} ${chip.filament.name}` : "Not in the catalog";
  const detail = [filament, grams(chip.remaining_grams), ...(chip.running_low ? ["running low"] : [])];
  return { title: `#${chip.number} ${chip.color?.name ?? "Unknown color"}`, detail: detail.join(" · ") };
}

/** The most colors a material row draws before "+N". */
export const SWATCHES = 8;

export type MaterialRow = { material: string; count: number; colors: SpoolColor[]; more: number };

/** A crowded place's spools by material, most first, each with its colors. */
export function byMaterial(spools: Chip[]): MaterialRow[] {
  const rows = new Map<string, { count: number; colors: Map<string, SpoolColor> }>();
  for (const spool of spools) {
    const material = spool.filament?.material ?? "Other";
    const row = rows.get(material) ?? { count: 0, colors: new Map() };
    row.count += 1;
    if (spool.color) row.colors.set(spool.color.id, spool.color);
    rows.set(material, row);
  }
  return [...rows]
    .map(([material, row]) => {
      const colors = [...row.colors.values()];
      return {
        material,
        count: row.count,
        colors: colors.slice(0, SWATCHES),
        more: Math.max(0, colors.length - SWATCHES),
      };
    })
    .sort((a, b) => b.count - a.count || a.material.localeCompare(b.material));
}

/** Where the spool is and where Return takes it, as the Where it is card reads it. */
export function whereLines(spool: Spool): { line: string; explain: string | null; home: string | null } {
  if (spool.archived_at) {
    return { line: `Nowhere: ${spool.archive_reason ? "archived" : "used up"}`, explain: null, home: null };
  }
  const place = spool.place;
  if (!place) {
    const home = spool.home?.path ?? null;
    return {
      line: "Not placed yet",
      explain: home ? `Back to ${home} when it comes out.` : "Move it to a shelf, a dryer or a printer.",
      home,
    };
  }
  const home = spool.home && spool.home.id !== place.id ? spool.home.path : null;
  return { line: place.path, explain: home ? `Back to ${home} when it comes out.` : null, home };
}

/** "61.4 kg", as One place counts what is left. */
export const kilograms = (grams: number) => `${(Math.round(grams / 100) / 10).toFixed(1)} kg`;

export type FilamentRow = {
  key: string;
  name: string;
  /** "PLA · 23 spools · 14.6 kg". */
  detail: string;
  colors: SpoolColor[];
  low: number;
  spools: number;
};

/** One row per filament on One place (Figma 149:2422), with its colors and what is left. */
export function filamentRows(groups: Group[]): FilamentRow[] {
  return groups.map((group) => {
    const colors = new Map<string, SpoolColor>();
    for (const spool of group.spools) if (spool.color) colors.set(spool.color.id, spool.color);
    const left = group.spools.reduce((sum, spool) => sum + spool.remaining_grams, 0);
    const filament = group.filament;
    const name = filament ? `${filament.brand} ${filament.name}` : "Not in the catalog";
    return {
      key: filament?.id ?? "unknown",
      name,
      detail: [filament?.material, counted(group.spools.length, "spool", "spools"), kilograms(left)]
        .filter(Boolean)
        .join(" · "),
      colors: [...colors.values()],
      low: group.spools.filter((spool) => spool.running_low).length,
      spools: group.spools.length,
    };
  });
}

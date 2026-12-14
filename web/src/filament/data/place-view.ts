// What One place shows, as its address keeps it: the search and material, which view, and the
// filament or spot a person opened. Nothing here renders.

import { filamentRows } from "./places";
import { filtered, noFilters, spoolFiltersFrom } from "./spool-filters";
import { type Group, groupKey } from "./spools";
import { atSpot, type Grid, type SpotKey, spotWords } from "./spots";

/** Columns and rows (a shelf or cabinet only), one row per filament, or every spool. */
export type Show = "spots" | "filaments" | "every";

/**
 * `show` is null for the place's own first view. `filament` is the group a By filament row opened
 * (a filament id, or "unknown"); `spot` is the spot a Columns and rows spot opened.
 */
export type PlaceView = {
  q: string;
  material: string | null;
  show: Show | null;
  filament: string | null;
  spot: SpotKey | null;
};

const SHOWS: Show[] = ["spots", "filaments", "every"];

export function placeViewFrom(search: string): PlaceView {
  const params = new URLSearchParams(search);
  const show = params.get("view");
  return {
    ...spoolFiltersFrom(search),
    show: SHOWS.find((value) => value === show) ?? null,
    filament: params.get("filament"),
    spot: params.get("spot"),
  };
}

/**
 * Every place opens on one row per filament: a shelf's columns and rows are often not set up yet.
 * Columns and rows stays a choice for a shelf or cabinet.
 */
const FIRST_SHOW: Show = "filaments";

/** The view to show: the one chosen, or the place's first. */
export const shownOf = (view: PlaceView, grid: boolean): Show => {
  const show = view.show ?? FIRST_SHOW;
  return show === "spots" && !grid ? "filaments" : show;
};

export function placeSearch(view: PlaceView): string {
  const params = new URLSearchParams();
  if (view.q.trim()) params.set("q", view.q);
  if (view.material) params.set("material", view.material);
  if (view.show && view.show !== FIRST_SHOW) params.set("view", view.show);
  if (view.filament) params.set("filament", view.filament);
  if (view.spot) params.set("spot", view.spot);
  const text = params.toString();
  return text ? `?${text}` : "";
}

export { groupKey };

/** The place's filaments that match the search, the material, and the filament or spot opened. */
export function placeGroups(groups: Group[], view: PlaceView): Group[] {
  const spot = view.spot;
  const matching = filtered(
    groups.filter((group) => !view.filament || groupKey(group) === view.filament),
    { ...noFilters, q: view.q, material: view.material },
  );
  if (!spot) return matching;
  return matching
    .map((group) => ({
      ...group,
      spools: group.spools.filter((spool) =>
        atSpot({ column: spool.place?.column ?? null, row: spool.place?.row ?? null }, spot),
      ),
    }))
    .filter((group) => group.spools.length > 0);
}

/** What a By filament row or a spot opened: its name, and the change that goes back. */
export type Opened = { name: string; back: Partial<PlaceView> };

function openedFilament(filament: string, groups: Group[]): Opened {
  const row = filamentRows(groups.filter((group) => groupKey(group) === filament))[0];
  return { name: row?.name ?? "A filament no longer here", back: { filament: null, show: "filaments" } };
}

function openedSpot(spot: SpotKey, grid: Grid): Opened | null {
  const back: Partial<PlaceView> = { spot: null, show: "spots" };
  if (spot === "none") return { name: "No spot yet", back };
  const [column, row] = spot.split("-").map(Number);
  return column && row ? { name: spotWords(grid, column, row), back } : null;
}

/** The filament or spot the list is narrowed to, if any, so a chip can name it. */
export function openedOf(view: PlaceView, groups: Group[], grid: Grid | null): Opened | null {
  if (view.filament) return openedFilament(view.filament, groups);
  return view.spot && grid ? openedSpot(view.spot, grid) : null;
}

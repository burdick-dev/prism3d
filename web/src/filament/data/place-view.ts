// What One place shows, as its address keeps it: the search and material, which view, and the
// filament or spot a person opened. Nothing here renders.

import { filtered, type Group, spoolFiltersFrom } from "./spools";
import { atSpot, type SpotKey } from "./spots";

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

/** A shelf or cabinet opens on its columns and rows; any other place on one row per filament. */
export const firstShow = (grid: boolean): Show => (grid ? "spots" : "filaments");

/** The view to show: the one chosen, or the place's first. */
export const shownOf = (view: PlaceView, grid: boolean): Show => {
  const show = view.show ?? firstShow(grid);
  return show === "spots" && !grid ? "filaments" : show;
};

export function placeSearch(view: PlaceView, grid: boolean): string {
  const params = new URLSearchParams();
  if (view.q.trim()) params.set("q", view.q);
  if (view.material) params.set("material", view.material);
  if (view.show && view.show !== firstShow(grid)) params.set("view", view.show);
  if (view.filament) params.set("filament", view.filament);
  if (view.spot) params.set("spot", view.spot);
  const text = params.toString();
  return text ? `?${text}` : "";
}

export const groupKey = (group: Group) => group.filament?.id ?? "unknown";

/** The place's filaments that match the search, the material, and the filament or spot opened. */
export function placeGroups(groups: Group[], view: PlaceView): Group[] {
  const spot = view.spot;
  const matching = filtered(
    groups.filter((group) => !view.filament || groupKey(group) === view.filament),
    { q: view.q, material: view.material, low: false, used: false },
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

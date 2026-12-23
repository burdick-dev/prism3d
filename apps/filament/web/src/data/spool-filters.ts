// My spools' search and filters, as the page's address keeps them, and how they narrow your spools.
// Nothing here renders.

import type { OnOrderSpool } from "./on-order";
import { sameBrand } from "./spool-brands";
import type { UsedUpSpool } from "./spool-changes";
import type { Counts, FilamentName, Group, ListedSpool, PlaceKind, SpoolPlace } from "./spools";
import { HOLDING as holdingName } from "./spools";

/** The service's `drying` count is a place count, not a record of drying runs. */
export type PlaceGroup = "printers" | "dryers";

function placeGroup(kind?: PlaceKind): PlaceGroup | null {
  if (kind === "ams" || kind === "external") return "printers";
  return kind === "dryer" ? "dryers" : null;
}

/** Place codes have three characters, so this can never name a physical place. */
const HOLDING = "holding";

type PlaceOption = { code: string; label: string; group: PlaceGroup | null };

/** One choice per occupied place, using codes to distinguish otherwise identical names. */
export function placeOptions(groups: Group[]): PlaceOption[] {
  const places = new Map<string, SpoolPlace>();
  for (const { spools } of groups) {
    for (const { place } of spools) if (place) places.set(place.code, place);
  }
  const options: PlaceOption[] = [
    { code: "", label: "All places", group: null },
    { code: HOLDING, label: holdingName, group: null },
  ];
  const names = new Map(options.map(({ label }) => [label, 1]));
  for (const { name } of places.values()) names.set(name, (names.get(name) ?? 0) + 1);
  for (const { code, name, kind } of [...places.values()].sort((a, b) => a.name.localeCompare(b.name))) {
    const label = names.get(name) === 1 ? name : `${name} · ${code}`;
    options.push({ code, label, group: placeGroup(kind) });
  }
  return options;
}

/** My spools' search and filters, as they are kept in the page's address. */
export type SpoolFilters = {
  q: string;
  material: string | null;
  brand: string | null;
  in: PlaceGroup | null;
  /** One place code, HOLDING for unplaced spools, or null for all places. */
  place: string | null;
  low: boolean;
  used: boolean;
  /** The spools on order: `?ordered=true`. */
  ordered: boolean;
};

function groupFrom(value: string | null): PlaceGroup | null {
  if (value === "drying") return "dryers"; // Older My spools links.
  return value === "printers" || value === "dryers" ? value : null;
}

export function spoolFiltersFrom(search: string): SpoolFilters {
  const params = new URLSearchParams(search);
  const used = params.get("used") === "true";
  const ordered = params.get("ordered") === "true";
  return {
    q: params.get("q") ?? "",
    material: params.get("material"),
    brand: params.get("brand"),
    in: groupFrom(params.get("in")),
    place: used || ordered ? null : params.get("place") || null,
    low: params.get("low") === "true",
    used,
    ordered,
  };
}

/** No search and no filter: every spool. */
export const noFilters: SpoolFilters = spoolFiltersFrom("");

export function spoolSearchOf(filters: SpoolFilters): string {
  const entries: [string, string | null | false][] = [
    ["q", filters.q.trim() !== "" && filters.q],
    ["material", filters.material],
    ["brand", filters.brand],
    ["in", filters.in],
    ["place", filters.place],
    ["low", filters.low && "true"],
    ["used", filters.used && "true"],
    ["ordered", filters.ordered && "true"],
  ];
  const text = new URLSearchParams(entries.filter((entry): entry is [string, string] => Boolean(entry[1]))).toString();
  return text ? `?${text}` : "";
}

/** The materials of the spools you have, in the order first seen. */
export function materialsOf(groups: Group[]): string[] {
  const seen = new Set<string>();
  for (const group of groups) if (group.filament) seen.add(group.filament.material);
  return [...seen];
}

const filamentMatches = (filament: FilamentName | null, filters: SpoolFilters) =>
  (!filters.material || filament?.material === filters.material) &&
  (!filters.brand || sameBrand(filament?.brand, filters.brand));

const groupMatches = (group: Group, filters: SpoolFilters) => filamentMatches(group.filament, filters);

const wordsOf = (filters: SpoolFilters) => filters.q.toLowerCase().split(/\s+/).filter(Boolean);

/** Whether every word searched for is in one of `parts`. */
const hasWords = (parts: (string | null | undefined)[], words: string[]) => {
  const text = parts.filter(Boolean).join(" ").toLowerCase();
  return words.every((word) => text.includes(word));
};

/**
 * The search matches a spool's color, or what the seller called one whose filament is to be chosen,
 * its filament's brand and name, its place, its code in any case, where it was purchased from, or
 * its purchase order number.
 */
function searchMatches(group: Group, spool: ListedSpool, words: string[]) {
  const filament = group.filament;
  return hasWords(
    [
      filament?.brand,
      filament?.name,
      spool.color?.name,
      spool.to_choose,
      spool.place?.path ?? holdingName,
      spool.code,
      spool.seller,
      spool.order_number,
    ],
    words,
  );
}

const spoolMatches = (group: Group, spool: ListedSpool, filters: SpoolFilters, words: string[]) =>
  (!filters.low || spool.running_low) &&
  (!filters.in || placeGroup(spool.place?.kind) === filters.in) &&
  (!filters.place || (spool.place?.code ?? HOLDING) === filters.place) &&
  searchMatches(group, spool, words);

/** Each group cut to the spools that match, without groups left empty. */
export function filtered(groups: Group[], filters: SpoolFilters): Group[] {
  const words = wordsOf(filters);
  return groups
    .filter((group) => groupMatches(group, filters))
    .map((group) => ({ ...group, spools: group.spools.filter((spool) => spoolMatches(group, spool, filters, words)) }))
    .filter((group) => group.spools.length > 0);
}

/** Whether the list shows the spools out of stock, used up or on order, in place of the groups. */
export const outOfStock = (filters: SpoolFilters) => filters.used || filters.ordered;

/** The used-up or on-order spools the search, material and brand let through, searched as the others are. */
export function listFiltered<T extends UsedUpSpool | OnOrderSpool>(spools: T[], filters: SpoolFilters): T[] {
  const words = wordsOf(filters);
  return spools.filter(
    (spool) =>
      filamentMatches(spool.filament, filters) &&
      hasWords(
        [
          spool.filament?.brand,
          spool.filament?.name,
          spool.color?.name,
          "to_choose" in spool ? spool.to_choose : null,
          spool.code,
          spool.seller,
          spool.order_number,
        ],
        words,
      ),
  );
}

/** Show counts respect search, material and brand, and for in-stock spools, the selected place. */
export function viewCounts(
  groups: Group[],
  lists: { usedUp: UsedUpSpool[]; onOrder: OnOrderSpool[] },
  filters: SpoolFilters,
): Counts {
  const narrowed = filtered(groups, { ...filters, in: null, low: false }).flatMap((group) => group.spools);
  const count = (keep: (spool: ListedSpool) => boolean) => narrowed.filter(keep).length;
  return {
    spools: narrowed.length,
    in_printers: count((spool) => placeGroup(spool.place?.kind) === "printers"),
    drying: count((spool) => placeGroup(spool.place?.kind) === "dryers"),
    running_low: count((spool) => spool.running_low),
    used_up: listFiltered(lists.usedUp, filters).length,
    on_order: listFiltered(lists.onOrder, filters).length,
  };
}

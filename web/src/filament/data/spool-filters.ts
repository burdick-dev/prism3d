// My spools' search and filters, as the page's address keeps them, and how they narrow your spools.
// Nothing here renders.

import type { Group, ListedSpool, PlaceKind } from "./spools";

/** Spools in a printer (an AMS slot or an external holder), or in a dryer: `?in=printers`, `?in=drying`. */
export type Holding = "printers" | "drying";

/** The places each holding counts, as the service counts In printers and Drying. */
const holdingKinds: Record<Holding, PlaceKind[]> = { printers: ["ams", "external"], drying: ["dryer"] };

/** My spools' search and filters, as they are kept in the page's address. */
export type SpoolFilters = {
  q: string;
  material: string | null;
  brand: string | null;
  in: Holding | null;
  low: boolean;
  used: boolean;
};

const holdingOf = (value: string | null): Holding | null => (value === "printers" || value === "drying" ? value : null);

export function spoolFiltersFrom(search: string): SpoolFilters {
  const params = new URLSearchParams(search);
  return {
    q: params.get("q") ?? "",
    material: params.get("material"),
    brand: params.get("brand"),
    in: holdingOf(params.get("in")),
    low: params.get("low") === "true",
    used: params.get("used") === "true",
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
    ["low", filters.low && "true"],
    ["used", filters.used && "true"],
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

/** The brands of the spools you have, most spools first, then by name. Spools with no brand have none. */
export function brandsOf(groups: Group[]): string[] {
  const spools = new Map<string, number>();
  for (const group of groups) {
    const brand = group.filament?.brand;
    if (brand) spools.set(brand, (spools.get(brand) ?? 0) + group.spools.length);
  }
  return [...spools].sort(([a, m], [b, n]) => n - m || a.localeCompare(b)).map(([brand]) => brand);
}

const groupMatches = (group: Group, filters: SpoolFilters) =>
  (!filters.material || group.filament?.material === filters.material) &&
  (!filters.brand || group.filament?.brand === filters.brand);

const held = (spool: ListedSpool, holding: Holding | null) =>
  !holding || holdingKinds[holding].some((kind) => kind === spool.place?.kind);

/** The search matches a spool's color, its filament's brand and name, its place, or its number, with or without "#". */
function searchMatches(group: Group, spool: ListedSpool, words: string[]) {
  const text = [group.filament?.brand, group.filament?.name, spool.color?.name, spool.place?.path, `#${spool.number}`]
    .filter(Boolean)
    .join(" ")
    .toLowerCase();
  return words.every((word) => text.includes(word));
}

const spoolMatches = (group: Group, spool: ListedSpool, filters: SpoolFilters, words: string[]) =>
  (!filters.low || spool.running_low) && held(spool, filters.in) && searchMatches(group, spool, words);

/** Each group cut to the spools that match, without groups left empty. */
export function filtered(groups: Group[], filters: SpoolFilters): Group[] {
  const words = filters.q.toLowerCase().split(/\s+/).filter(Boolean);
  return groups
    .filter((group) => groupMatches(group, filters))
    .map((group) => ({ ...group, spools: group.spools.filter((spool) => spoolMatches(group, spool, filters, words)) }))
    .filter((group) => group.spools.length > 0);
}

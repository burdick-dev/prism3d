// My spools' search and filters, as the page's address keeps them, and how they narrow your spools.
// Nothing here renders.

import type { Group } from "./spools";

/** My spools' search and filters, as they are kept in the page's address. */
export type SpoolFilters = { q: string; material: string | null; low: boolean; used: boolean };

export function spoolFiltersFrom(search: string): SpoolFilters {
  const params = new URLSearchParams(search);
  return {
    q: params.get("q") ?? "",
    material: params.get("material"),
    low: params.get("low") === "true",
    used: params.get("used") === "true",
  };
}

export function spoolSearchOf(filters: SpoolFilters): string {
  const params = new URLSearchParams();
  if (filters.q.trim()) params.set("q", filters.q);
  if (filters.material) params.set("material", filters.material);
  if (filters.low) params.set("low", "true");
  if (filters.used) params.set("used", "true");
  const text = params.toString();
  return text ? `?${text}` : "";
}

/** The materials of the spools you have, in the order first seen. */
export function materialsOf(groups: Group[]): string[] {
  const seen = new Set<string>();
  for (const group of groups) if (group.filament) seen.add(group.filament.material);
  return [...seen];
}

/**
 * Each group cut to the spools that match, without groups left empty. The search matches a
 * spool's color, its filament's brand and name, its place, or its number, with or without "#".
 */
export function filtered(groups: Group[], filters: SpoolFilters): Group[] {
  const words = filters.q.toLowerCase().split(/\s+/).filter(Boolean);
  return groups
    .filter((group) => !filters.material || group.filament?.material === filters.material)
    .map((group) => ({
      ...group,
      spools: group.spools.filter((spool) => {
        if (filters.low && !spool.running_low) return false;
        const text = [
          group.filament?.brand,
          group.filament?.name,
          spool.color?.name,
          spool.place?.path,
          `#${spool.number}`,
        ]
          .filter(Boolean)
          .join(" ")
          .toLowerCase();
        return words.every((word) => text.includes(word));
      }),
    }))
    .filter((group) => group.spools.length > 0);
}

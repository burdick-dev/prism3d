// The brands of your spools, as My spools' brand row shows them. Brands that differ only by letter
// case or surrounding spaces are one brand. Nothing here renders.

import type { Group } from "./spools";

/** What a brand is compared by: "ELEGOO", "Elegoo" and " elegoo " are one brand. */
const brandKey = (brand: string) => brand.trim().toLowerCase();

/** Whether a spool's brand is the brand chosen, ignoring letter case. */
export const sameBrand = (brand: string | undefined, chosen: string) =>
  brand !== undefined && brandKey(brand) === brandKey(chosen);

/** One way a brand is spelled: how many spools use it, and whether the catalog does. */
type Spelling = { name: string; spools: number; catalog: boolean };

/** The spelling most spools use; on a tie the catalog's, then the first by name. */
const shownFirst = (a: Spelling, b: Spelling) =>
  b.spools - a.spools || Number(b.catalog) - Number(a.catalog) || a.name.localeCompare(b.name);
const shownOf = (spellings: Spelling[]) =>
  spellings.reduce((shown, next) => (shownFirst(next, shown) < 0 ? next : shown)).name;

const spoolsOf = (spellings: Spelling[]) => spellings.reduce((sum, spelling) => sum + spelling.spools, 0);

function add(spellings: Spelling[], name: string, group: Group) {
  const known = spellings.find((spelling) => spelling.name === name);
  const spelling = known ?? { name, spools: 0, catalog: false };
  spelling.spools += group.spools.length;
  spelling.catalog ||= Boolean(group.filament?.id);
  if (!known) spellings.push(spelling);
}

/**
 * The brands of the spools you have, each by the spelling most of its spools use, most spools
 * first, then by name. Spools with no brand have none.
 */
export function brandsOf(groups: Group[]): string[] {
  const brands = new Map<string, Spelling[]>();
  for (const group of groups) {
    const name = group.filament?.brand.trim();
    if (!name) continue;
    const spellings = brands.get(brandKey(name)) ?? [];
    add(spellings, name, group);
    brands.set(brandKey(name), spellings);
  }
  return [...brands.values()]
    .map((spellings) => ({ name: shownOf(spellings), spools: spoolsOf(spellings) }))
    .sort((a, b) => b.spools - a.spools || a.name.localeCompare(b.name))
    .map((brand) => brand.name);
}

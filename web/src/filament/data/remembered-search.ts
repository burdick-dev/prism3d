/** My spools' address, without its search. */
export const MY_SPOOLS = "/filament/spools";
/** The catalog's address, without its search. */
export const CATALOG = "/filament/catalog";

type Remembered = typeof MY_SPOOLS | typeof CATALOG;

const keyOf = (path: Remembered) => `prism3d.filament.search:${path}`;

/**
 * Keeps a list's search and filters for this browser tab, so the way back to it from a spool, a
 * filament or another section returns to what was shown.
 */
export function rememberSearch(path: Remembered, search: string) {
  try {
    sessionStorage.setItem(keyOf(path), search);
  } catch {
    // Storage can be refused, as in a private window; the list then opens unfiltered.
  }
}

/** The way back to a list, with the search and filters it last had in this tab. */
export function rememberedAddress(path: Remembered): string {
  try {
    return path + (sessionStorage.getItem(keyOf(path)) ?? "");
  } catch {
    return path;
  }
}

/** The way back to My spools, with what it last showed. */
export const mySpoolsAddress = () => rememberedAddress(MY_SPOOLS);

/** The way back to the catalog, with what it last showed. */
export const catalogAddress = () => rememberedAddress(CATALOG);

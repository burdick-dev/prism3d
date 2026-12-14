/** My spools' address, without its search. */
export const MY_SPOOLS = "/filament/spools";

const KEY = "prism3d.filament.my-spools-search";

/**
 * Keeps My spools' search, material, brand and view for this browser tab, so the way back to it
 * from a spool or another section returns to what was shown.
 */
export function rememberSpoolSearch(search: string) {
  try {
    sessionStorage.setItem(KEY, search);
  } catch {
    // Storage can be refused, as in a private window; My spools then opens unfiltered.
  }
}

/** The way back to My spools, with the search and filters it last had in this tab. */
export function mySpoolsAddress(): string {
  try {
    return MY_SPOOLS + (sessionStorage.getItem(KEY) ?? "");
  } catch {
    return MY_SPOOLS;
  }
}

// Linking custom spools to the catalog (#123): the colors the service suggests, the values that
// differ, and the link a person confirms. Nothing here renders.

import type { RequestContext } from "@prism3d/shared/runtime";
import { read } from "./catalog";
import { readChanged, send } from "./spool-changes";
import type { FilamentName, Spool, SpoolColor } from "./spools";

/** A value the spools have differently from the catalog, by the key edits use, and which have it. */
export type LinkRow = { key: string; spool: unknown; catalog: unknown; spools: string[] };

/** A catalog color some custom spools match, and the values to choose between. */
export type Suggestion = { color: SpoolColor; filament: FilamentName; spools: string[]; rows: LinkRow[] };

/** Whose value a row keeps. The catalog's is chosen until the person picks the spool's. */
export type Keep = "spool" | "catalog";

export const getSuggestions = (context: RequestContext) => read<Suggestion[]>("/api/filament/spools/links", context);

export const getSuggestion = (code: string, context: RequestContext) =>
  read<Suggestion | null>(`/api/filament/spools/${code}/link`, context);

/** The values that differ for linking custom spool `code` to catalog color `color`, which the person found. */
export const getChosenLink = (code: string, color: string, context: RequestContext) =>
  readChanged<Suggestion>(`/api/filament/spools/${code}/link?color=${encodeURIComponent(color)}`, context);

/** Links the suggestion's spools, keeping for each row the side `keeps` names, by the row's place. */
export function linkSpools(suggestion: Suggestion, keeps: Keep[]) {
  const choices = suggestion.rows.map((row, at) => ({
    key: row.key,
    spool: row.spool,
    catalog: row.catalog,
    keep: keeps[at] ?? "catalog",
  }));
  return send<{ spools: Spool[] }>("POST", "/api/filament/spools/link", {
    color_id: suggestion.color.id,
    spools: suggestion.spools,
    choices,
  });
}

/** "ELEGOO PLA Sparkle · Dark Gray": the catalog's names for the color. */
export const colorText = (suggestion: Suggestion) =>
  `${suggestion.filament.brand} ${suggestion.filament.name} · ${suggestion.color.name}`;

// Linking custom spools to the catalog (#123): the colours the service suggests, the values that
// differ, and the link a person confirms. Nothing here renders.

import { read } from "./catalog";
import { send } from "./spool-changes";
import type { FilamentName, Spool, SpoolColor } from "./spools";
import { useLoad } from "./use-catalog";

/** A value the spools have differently from the catalog, by the key edits use, and which have it. */
export type LinkRow = { key: string; spool: unknown; catalog: unknown; spools: number[] };

/** A catalog colour some custom spools match, and the values to choose between. */
export type Suggestion = { color: SpoolColor; filament: FilamentName; spools: number[]; rows: LinkRow[] };

/** Whose value a row keeps. The catalog's is chosen until the person picks the spool's. */
export type Keep = "spool" | "catalog";

export const getSuggestions = () => read<Suggestion[]>("/api/filament/spools/links");

export const getSuggestion = (number: number) => read<Suggestion | null>(`/api/filament/spools/${number}/link`);

/** The values that differ for linking custom spool `number` to catalog colour `color`, which the person found. */
export const getChosenLink = (number: number, color: string) =>
  send<Suggestion>("GET", `/api/filament/spools/${number}/link?color=${encodeURIComponent(color)}`);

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

/** "#57", "#57 and #58", "#57, #58 and #61". */
export function numbersText(numbers: number[]): string {
  const named = numbers.map((number) => `#${number}`);
  const last = named.pop();
  return named.length ? `${named.join(", ")} and ${last}` : (last ?? "");
}

/** "ELEGOO PLA Sparkle · Dark Gray": the catalog's names for the colour. */
export const colorText = (suggestion: Suggestion) =>
  `${suggestion.filament.brand} ${suggestion.filament.name} · ${suggestion.color.name}`;

/**
 * The custom spools you have that the catalog now has, for My spools; read again when `revision`
 * changes. A suggestion that cannot be read is not shown: nothing is lost by not suggesting.
 */
export function useSuggestions(revision: number) {
  return useLoad<Suggestion[]>(`links ${revision}`, () => getSuggestions().catch(() => [])).value ?? [];
}

/** The suggestion for a custom spool, read again when it changes; null for a linked spool. */
export function useSuggestion(spool: Spool | null) {
  const key = spool?.custom ? `link ${spool.number} ${spool.history.length}` : "no link";
  const load = async () => (spool?.custom ? getSuggestion(spool.number).catch(() => null) : null);
  return useLoad<Suggestion | null>(key, load).value ?? null;
}

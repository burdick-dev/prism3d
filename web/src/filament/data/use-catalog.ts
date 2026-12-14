import { useEffect, useRef, useState } from "react";
import {
  type Card,
  type ColorPage,
  type FilamentPage,
  type Filters,
  filtersFrom,
  getColor,
  getFilament,
  getOverview,
  type Overview,
  SignedOut,
  searchFilaments,
} from "./catalog";

export const unread = "The filament catalog could not be read. Reload the page to try again.";

/** Runs `load` once per `key`, ignoring an answer that arrives after the key has moved on. */
export function useLoad<T>(key: string, load: () => Promise<T>): { value: T | null; error: string | null } {
  const [state, setState] = useState<{ key: string; value: T | null; error: string | null }>({
    key: "",
    value: null,
    error: null,
  });
  useEffect(() => {
    let live = true;
    load().then(
      (value) => live && setState({ key, value, error: null }),
      (error) => live && !(error instanceof SignedOut) && setState({ key, value: null, error: unread }),
    );
    return () => {
      live = false;
    };
  }, [key]);
  return state.key === key ? state : { value: null, error: null };
}

/** The last answer each kept list had, for as long as the page is open. */
const kept = new Map<string, unknown>();

/** Forgets every kept answer; for tests, which each start from an empty page. */
export const forgetKept = () => kept.clear();

/**
 * `useLoad`, but while a read is on its way the list shows the answer it last had, so coming back
 * to it draws at once and the newer answer replaces it when it comes.
 */
export function useKept<T>(slot: string, key: string, load: () => Promise<T>) {
  const loaded = useLoad<T>(key, load);
  if (loaded.value !== null) kept.set(slot, loaded.value);
  return { value: loaded.value ?? (kept.get(slot) as T | undefined) ?? null, error: loaded.error };
}

/** The catalog's counts and the materials and brands to filter by. */
export const useOverview = () => useLoad<Overview>("overview", getOverview);

/** A filament's page; `value` stays null while it loads, and `missing` is set for an unknown id. */
export function useFilament(id: string) {
  const { value, error } = useLoad<FilamentPage | "missing">(id, async () => (await getFilament(id)) ?? "missing");
  return { page: value === "missing" ? null : value, missing: value === "missing", error };
}

/** A color's page; `value` stays null while it loads, and `missing` is set for an unknown id. */
export function useColor(id: string) {
  const { value, error } = useLoad<ColorPage | "missing">(`color ${id}`, async () => (await getColor(id)) ?? "missing");
  return { page: value === "missing" ? null : value, missing: value === "missing", error };
}

type Found = { total: number; cards: Card[]; attribution: string | null };

/**
 * The filaments matching `search`, a page at a time. `more` adds the next page; until the first
 * answer arrives `found` is null.
 */
export function useResults(search: string) {
  const filters: Filters = filtersFrom(search);
  const first = useLoad<Found>(search, async () => {
    const page = await searchFilaments(filters, 0);
    return { total: page.total, cards: page.filaments, attribution: page.attribution };
  });
  const [extra, setExtra] = useState<{ search: string; cards: Card[]; error: string | null }>({
    search,
    cards: [],
    error: null,
  });
  // The search a next page is loading for. A page that arrives after the search has changed is
  // dropped, and does not hold up the new search's Show more.
  const [loadingFor, setLoadingFor] = useState<string | null>(null);
  const current = useRef(search);
  current.current = search;
  const busy = loadingFor === search;
  const added = extra.search === search ? extra : { cards: [], error: null };
  const found = first.value ? { ...first.value, cards: [...first.value.cards, ...added.cards] } : null;

  async function more() {
    if (!found || busy) return;
    setLoadingFor(search);
    try {
      const page = await searchFilaments(filters, found.cards.length);
      if (current.current === search) setExtra({ search, cards: [...added.cards, ...page.filaments], error: null });
    } catch (error) {
      const live = current.current === search && !(error instanceof SignedOut);
      if (live) setExtra({ search, cards: added.cards, error: unread });
    } finally {
      setLoadingFor((loading) => (loading === search ? null : loading));
    }
  }

  return { found, error: first.error ?? added.error, more, busy };
}

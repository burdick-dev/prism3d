import { useEffect, useState } from "react";
import {
  type Card,
  type FilamentPage,
  type Filters,
  filtersFrom,
  getFilament,
  getOverview,
  type Overview,
  SignedOut,
  searchFilaments,
} from "./catalogue";

export const unread = "The filament catalogue could not be read. Reload the page to try again.";

/** Runs `load` once per `key`, ignoring an answer that arrives after the key has moved on. */
function useLoad<T>(key: string, load: () => Promise<T>): { value: T | null; error: string | null } {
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

/** The catalogue's counts and the materials and brands to filter by. */
export const useOverview = () => useLoad<Overview>("overview", getOverview);

/** A filament's page; `value` stays null while it loads, and `missing` is set for an unknown id. */
export function useFilament(id: string) {
  const { value, error } = useLoad<FilamentPage | "missing">(id, async () => (await getFilament(id)) ?? "missing");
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
  const [busy, setBusy] = useState(false);
  const added = extra.search === search ? extra : { cards: [], error: null };
  const found = first.value ? { ...first.value, cards: [...first.value.cards, ...added.cards] } : null;

  async function more() {
    if (!found || busy) return;
    setBusy(true);
    try {
      const page = await searchFilaments(filters, found.cards.length);
      setExtra({ search, cards: [...added.cards, ...page.filaments], error: null });
    } catch (error) {
      if (!(error instanceof SignedOut)) setExtra({ search, cards: added.cards, error: unread });
    } finally {
      setBusy(false);
    }
  }

  return { found, error: first.error ?? added.error, more, busy };
}

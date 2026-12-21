import { useInfiniteQuery } from "@tanstack/react-query";
import {
  type ColorPage,
  type FilamentPage,
  filtersFrom,
  getColor,
  getFilament,
  getOverview,
  type Overview,
  searchFilaments,
} from "./catalog";
import { keys, queryClient, unread, useRead } from "./query";
import { SignedOut } from "./request";

export { unread };

/**
 * Reads `load` under `key`, an answer only one page or dialog asks for, often to start a form from.
 * `value` stays null until this visit's answer comes, so a form never starts from an old one.
 */
export const useLoad = <T>(key: string, load: () => Promise<T>) => useRead<T>([key], load, { fresh: true });

/** The catalog's counts and the materials and brands to filter by. */
export const useOverview = () => useRead<Overview>([...keys.catalog, "overview"], getOverview);

/** A filament's page; `value` stays null while it loads, and `missing` is set for an unknown id. */
export function useFilament(id: string) {
  const { value, error } = useRead<FilamentPage | "missing">(
    [...keys.catalog, "filament", id],
    async () => (await getFilament(id)) ?? "missing",
  );
  return { page: value === "missing" ? null : value, missing: value === "missing", error };
}

/** A color's page; `value` stays null while it loads, and `missing` is set for an unknown id. */
export function useColor(id: string) {
  const { value, error } = useRead<ColorPage | "missing">(
    [...keys.catalog, "color", id],
    async () => (await getColor(id)) ?? "missing",
  );
  return { page: value === "missing" ? null : value, missing: value === "missing", error };
}

/**
 * The filaments matching `search`, a page at a time. `more` adds the next page; until the first
 * answer arrives `found` is null. Each search keeps its own pages, so a page that comes after the
 * search has changed lands on the old search and does not hold up the new one's Show more.
 */
export function useResults(search: string) {
  const query = useInfiniteQuery(
    {
      queryKey: [...keys.catalog, "search", search],
      queryFn: ({ pageParam }) => searchFilaments(filtersFrom(search), pageParam),
      initialPageParam: 0,
      getNextPageParam: (_last, pages) => pages.reduce((shown, page) => shown + page.filaments.length, 0),
    },
    queryClient,
  );
  const pages = query.data?.pages ?? [];
  const first = pages[0];
  const found = first
    ? { total: first.total, cards: pages.flatMap((page) => page.filaments), attribution: first.attribution }
    : null;
  // Show more waits while the search is read again: the pages it would add to may have shifted.
  const busy = query.isFetching;
  const error = query.error && !(query.error instanceof SignedOut) ? unread : null;

  async function more() {
    if (!found || busy) return;
    await query.fetchNextPage();
  }

  return { found, error, more, busy };
}

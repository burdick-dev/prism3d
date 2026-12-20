import { QueryClient, useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { getDiscoverSettings, type SearchScope, searchDiscover } from "./api";

/** These answers belong to this visit; no settings or searches are persisted in the browser. */
function useDiscoverClient() {
  const [client] = useState(() => new QueryClient({ defaultOptions: { queries: { retry: false } } }));
  return client;
}

export function useDiscoverSettings({ optional = false } = {}) {
  return useQuery(
    {
      queryKey: ["discover-settings"],
      queryFn: ({ signal }) => getDiscoverSettings(signal, optional),
      refetchOnWindowFocus: false,
      refetchOnReconnect: false,
    },
    useDiscoverClient(),
  );
}

export type DiscoverMatches = Extract<Awaited<ReturnType<typeof searchDiscover>>, { kind: "results" }> & {
  duplicates: boolean;
};
type SearchRequest = { scope: SearchScope; previous?: DiscoverMatches };

async function searchPage({ scope, previous }: SearchRequest) {
  const page = await searchDiscover(scope);
  if (page.kind === "scope_too_long") return page;

  const earlier = previous?.results ?? [];
  const results = appendListings(earlier, page.results);
  const added = results.length - earlier.length;
  return {
    results,
    duplicates: previous?.duplicates === true || added < page.results.length,
    partial: page.partial || previous?.partial === true,
    next_page: continuation(scope.page ?? 1, page.next_page, page.results.length, added),
    kind: page.kind,
  } satisfies DiscoverMatches;
}

function continuation(current: number, next: number | null, received: number, added: number) {
  if (next === null || next <= current) return null;
  // A filtered-out page with a continuation is not a repeat of earlier listings.
  return received > 0 && added === 0 ? null : next;
}

// The full listing URL includes the MakerWorld profile fragment. Keep the
// first copy so an already open preview or import never changes.
function appendListings(earlier: DiscoverMatches["results"], page: DiscoverMatches["results"]) {
  const results = new Map(earlier.map((item) => [item.url, item]));
  for (const item of page) {
    if (!results.has(item.url)) results.set(item.url, item);
  }
  return [...results.values()];
}

export function useDiscoverSearch() {
  // Only the latest explicit mutation is observed. A late page from an
  // earlier search cannot mutate the replacement search's list.
  const { data, variables, isError, isPending, mutate } = useMutation(
    { mutationFn: searchPage, networkMode: "always", gcTime: 0 },
    useDiscoverClient(),
  );
  const scope = variables?.scope;
  const matches = data?.kind === "results" ? data : variables?.previous;
  function loadMore() {
    if (!scope || !matches?.next_page || isPending) return;
    mutate({ scope: { ...scope, page: matches.next_page }, previous: matches });
  }
  return {
    scope,
    matches,
    isPending,
    isError,
    tooLong: data?.kind === "scope_too_long",
    submit: (scope: SearchScope) => mutate({ scope }),
    retry: () => variables && mutate(variables),
    loadMore,
  };
}

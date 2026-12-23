import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { enginesQuery, useDiscoverClient } from "../../settings/projects/legacy/use-discover";
import { isSearxngSearchIssue, type SearchScope, searchDiscover } from "./api";

export { useDiscoverSettings } from "../../settings/projects/legacy/use-discover";

export function useSearxngCatalog(visible: boolean) {
  return useQuery({ ...enginesQuery(visible), staleTime: 0, refetchOnWindowFocus: true }, useDiscoverClient());
}

export type DiscoverMatches = Extract<Awaited<ReturnType<typeof searchDiscover>>, { kind: "results" }> & {
  duplicates: boolean;
};
type SearchRequest = { scope: SearchScope; previous?: DiscoverMatches };

async function searchPage({ scope, previous }: SearchRequest) {
  const page = await searchDiscover(scope, previous?.searxng_revision);
  if (page.kind !== "results") return page;
  if (previous && page.searxng_revision !== previous.searxng_revision) {
    return { kind: "searxng_engines_changed" as const };
  }

  const earlier = previous?.results ?? [];
  const results = appendListings(earlier, page.results);
  const added = results.length - earlier.length;
  return {
    ...page,
    ...mergeEngineDetails(page, previous),
    results,
    duplicates: previous?.duplicates === true || added < page.results.length,
    partial: page.partial || previous?.partial === true,
    next_page: continuation(scope.page ?? 1, page.next_page, page.results.length, added),
  } satisfies DiscoverMatches;
}

function mergeEngineDetails(page: Omit<DiscoverMatches, "duplicates">, previous?: DiscoverMatches) {
  const engines = previous ? previous.searxng_engines : page.searxng_engines;
  const failed = [...new Set([...(previous?.failed_engines ?? []), ...(page.failed_engines ?? [])])];
  return { searxng_engines: engines, failed_engines: failed };
}

function continuation(current: number, next: number | null, received: number, added: number) {
  // A filtered-out page with a continuation is not a repeat of earlier listings.
  if (received > 0 && added === 0) return null;
  return (next ?? current) > current ? next : null;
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
  const [blockedProviders, setBlockedProviders] = useState<ReadonlySet<string>>(() => new Set());
  // Only the latest explicit mutation is observed. A late page from an
  // earlier search cannot mutate the replacement search's list.
  const { data, variables, isError, isPending, mutate } = useMutation(
    {
      mutationFn: searchPage,
      networkMode: "always",
      gcTime: 0,
      onSuccess: (page, { scope }) => {
        if (page.kind === "search_provider_setup_required") {
          // A later successful search with a different provider does not fix this connection.
          setBlockedProviders((current) => new Set([...current, scope.provider]));
        }
      },
    },
    useDiscoverClient(),
  );
  const scope = variables?.scope;
  const matches = data?.kind === "results" ? data : variables?.previous;
  const kind = data?.kind;
  const engineIssue = isSearxngSearchIssue(kind) ? kind : undefined;
  function loadMore() {
    if (!scope || !matches?.next_page || isPending || engineIssue) return;
    mutate({ scope: { ...scope, page: matches.next_page }, previous: matches });
  }
  function restart() {
    if (!scope) return;
    const { provider, query, domains } = scope;
    mutate({ scope: { provider, query, domains } });
  }
  return {
    scope,
    matches,
    isPending,
    isError,
    tooLong: kind === "scope_too_long",
    needsProviderSetup: kind === "search_provider_setup_required",
    blockedProviders,
    engineIssue,
    submit: (scope: SearchScope) => mutate({ scope }),
    retry: () => variables && mutate(variables),
    loadMore,
    restart,
  };
}

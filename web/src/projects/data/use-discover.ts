import { QueryClient, useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import {
  getDiscoverSettings,
  getSearxngEngines,
  isSearxngSearchIssue,
  putSearxngEngines,
  type SearchScope,
  type SearxngEngines,
  searchDiscover,
} from "./api";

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

const enginesKey = ["searxng-engines"];

function enginesQuery(visible: boolean) {
  return {
    queryKey: enginesKey,
    queryFn: ({ signal }: { signal: AbortSignal }) => getSearxngEngines(signal),
    enabled: visible,
    staleTime: Infinity,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  };
}

export function useSearxngCatalog(visible: boolean) {
  return useQuery({ ...enginesQuery(visible), staleTime: 0, refetchOnWindowFocus: true }, useDiscoverClient());
}

export function useSearxngEngines(visible: boolean) {
  const client = useDiscoverClient();
  const catalog = useQuery(enginesQuery(visible), client);
  const save = useMutation(
    {
      mutationFn: putSearxngEngines,
      onSuccess: (_, selected) => {
        client.setQueryData<SearxngEngines | null>(enginesKey, (current) =>
          current ? { ...current, selected } : current,
        );
      },
      networkMode: "always",
    },
    client,
  );
  return { catalog, save };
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

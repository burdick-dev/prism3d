import { QueryClient, useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { getDiscoverSettings, getSearxngEngines, putSearxngEngines, type SearxngEngines } from "./discover-api";

/** These answers belong to this visit; no settings or searches are persisted in the browser. */
export function useDiscoverClient() {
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

export function enginesQuery(visible: boolean) {
  return {
    queryKey: enginesKey,
    queryFn: ({ signal }: { signal: AbortSignal }) => getSearxngEngines(signal),
    enabled: visible,
    staleTime: Infinity,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  };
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

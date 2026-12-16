import { QueryClient, useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { getDiscoverSettings, searchDiscover } from "./api";

/** These answers belong to this visit; no settings or searches are persisted in the browser. */
function useDiscoverClient() {
  const [client] = useState(() => new QueryClient({ defaultOptions: { queries: { retry: false } } }));
  return client;
}

export function useDiscoverSettings(enabled = true) {
  return useQuery(
    {
      queryKey: ["discover-settings"],
      queryFn: ({ signal }) => getDiscoverSettings(signal),
      enabled,
      refetchOnWindowFocus: false,
      refetchOnReconnect: false,
    },
    useDiscoverClient(),
  );
}

export function useDiscoverSearch() {
  return useMutation({ mutationFn: searchDiscover }, useDiscoverClient());
}

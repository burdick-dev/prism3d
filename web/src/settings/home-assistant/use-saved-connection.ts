import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { workshopClient } from "../../workshop/data/query";
import { useOneAtATime } from "../../workshop/data/use-one-at-a-time";
import {
  type Connection,
  type ConnectionInput,
  isConnectionChanged,
  readConnection,
  readStatus,
  removeConnection,
  saveConnection,
  testConnection,
} from "./api";

const key = ["home-assistant", "settings"];
const pollMs = 10_000;
const emptyConnection: Connection = { url: null, token_saved: false };

export type ConnectionAction = "save" | "test" | "remove";

/** In the App only the host can manage the connection. Never request manual settings. */
export function useAppStatus(visible: boolean) {
  const query = useQuery(
    {
      queryKey: ["home-assistant", "status"],
      queryFn: ({ signal }) => readStatus(signal),
      refetchInterval: visible ? pollMs : false,
      gcTime: 0,
    },
    workshopClient,
  );
  if (!query.data) return { state: "checking" } as const;
  return query.data.ok ? query.data.data : ({ state: "disconnected" } as const);
}

export function useSavedConnection(visible: boolean) {
  const [pending, setPending] = useState<ConnectionAction | null>(null);
  const { run } = useOneAtATime();
  const query = useQuery(
    {
      queryKey: key,
      queryFn: async ({ signal }) => {
        const result = await readConnection(signal);
        if (!result.ok) throw new Error(result.error);
        return result.data;
      },
      staleTime: 0,
      refetchOnWindowFocus: false,
      refetchOnReconnect: false,
      refetchInterval: ({ state: { data } }) => (visible && !pending && data?.token_saved ? pollMs : false),
    },
    workshopClient,
  );

  function perform(action: ConnectionAction, work: () => Promise<void>) {
    run(async () => {
      setPending(action);
      try {
        // A read begun before a write must not replace the new snapshot.
        await workshopClient.cancelQueries({ queryKey: key });
        await work();
      } finally {
        setPending(null);
      }
    });
  }

  return {
    saved: query.data,
    readError: query.error?.message,
    refresh: query.refetch,
    pending,
    perform,
    async save(body: ConnectionInput) {
      const result = await saveConnection(body);
      if (result.ok) workshopClient.setQueryData(key, result.data);
      else if (isConnectionChanged(result)) await query.refetch();
      return result;
    },
    async test(url: string) {
      const result = await testConnection({ url });
      // Both success and refusal can change the monitored status.
      await query.refetch();
      return result;
    },
    async remove(revision: string) {
      const result = await removeConnection(revision);
      if (result.ok) {
        workshopClient.setQueryData(key, emptyConnection);
      }
      // Polling stops once the token is gone and is paused during writes.
      if (result.ok || isConnectionChanged(result)) await query.refetch();
      return result;
    },
  };
}

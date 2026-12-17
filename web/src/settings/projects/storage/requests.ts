import { QueryClient, useQuery } from "@tanstack/react-query";
import { useState } from "react";

const path = "/api/projects/storage/settings";
const key = ["projects-storage-settings"];
const modes = ["bundled", "external", "managed", "unavailable"] as const;

export type Destination = { endpoint: string | null; bucket: string; region: string };
export type StorageSettings = {
  mode: (typeof modes)[number];
  can_configure: boolean;
  destination_locked: boolean;
  revision: string;
  external: Destination | null;
  has_credentials: boolean;
};
export type StorageUpdate = { revision: string } & (
  | { mode: "bundled" }
  | ({ mode: "external"; access_key_id: string; secret_access_key: string } & Destination)
);

export class StorageConflict extends Error {}

function isDestination(value: Partial<Destination> | null | undefined): value is Destination {
  return (
    value != null &&
    (value.endpoint === null || typeof value.endpoint === "string") &&
    typeof value.bucket === "string" &&
    typeof value.region === "string"
  );
}

async function request(options: RequestInit): Promise<StorageSettings> {
  const response = await fetch(path, { credentials: "same-origin", redirect: "error", ...options });
  if (response.status === 409 && options.method === "PUT") throw new StorageConflict();
  // An upstream error can contain request data. Never display its body or redirect on a failed save.
  if (!response.ok) throw new Error(`Project storage request failed (${response.status})`);
  const data: Partial<StorageSettings> | null = await response.json();
  if (!isStorageSettings(data)) throw new Error("Unexpected project storage response");
  return data;
}

function isStorageSettings(data: Partial<StorageSettings> | null): data is StorageSettings {
  if (!data?.mode || !modes.includes(data.mode) || !hasEditState(data)) return false;
  return data.external === null ? data.mode !== "external" : isDestination(data.external);
}

function hasEditState(data: Partial<StorageSettings>) {
  return (
    typeof data.can_configure === "boolean" &&
    typeof data.destination_locked === "boolean" &&
    typeof data.revision === "string" &&
    typeof data.has_credentials === "boolean"
  );
}

export function useStorageSettings() {
  const [client] = useState(() => new QueryClient({ defaultOptions: { queries: { retry: false } } }));
  const query = useQuery(
    {
      queryKey: key,
      queryFn: ({ signal }) => request({ signal }),
      refetchOnWindowFocus: false,
      refetchOnReconnect: false,
    },
    client,
  );

  async function save(update: StorageUpdate) {
    const saved = await request({
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(update),
    });
    client.setQueryData(key, saved);
  }

  return { ...query, save, reload: async () => (await query.refetch()).isSuccess };
}

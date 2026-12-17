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
  if (value == null) return false;
  const { endpoint, bucket, region } = value;
  return (
    (endpoint === null || typeof endpoint === "string") && [bucket, region].every((part) => typeof part === "string")
  );
}

async function request(options: RequestInit): Promise<StorageSettings> {
  const response = await fetch(path, { credentials: "same-origin", redirect: "error", ...options });
  requireSuccess(response, options.method);
  const data: Partial<StorageSettings> | null = await response.json();
  if (!isStorageSettings(data)) throw new Error("Unexpected project storage response");
  return data;
}

function requireSuccess(response: Response, method?: string) {
  if (response.ok) return;
  if (method === "PUT" && response.status === 409) throw new StorageConflict();
  // An upstream error can contain request data. Never display its body.
  throw new Error(`Project storage request failed (${response.status})`);
}

function isStorageSettings(data: Partial<StorageSettings> | null): data is StorageSettings {
  if (!data) return false;
  return modes.some((mode) => mode === data.mode) && hasEditState(data) && hasExpectedDestination(data);
}

function hasExpectedDestination({ mode, external }: Partial<StorageSettings>) {
  return external === null ? mode !== "external" : isDestination(external);
}

function hasEditState({ can_configure, destination_locked, revision, has_credentials }: Partial<StorageSettings>) {
  const flags = [can_configure, destination_locked, has_credentials];
  return typeof revision === "string" && flags.every((flag) => typeof flag === "boolean");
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

import { QueryClient, useQuery } from "@tanstack/react-query";
import { useState } from "react";

const path = "/api/projects/storage/settings";
const key = ["projects-storage-settings"];
const kinds = ["bundled", "external", "managed", "filesystem"] as const;

export type Destination = { endpoint: string | null; bucket: string; region: string };
export type StorageLocation = {
  id: string;
  name: string;
  kind: (typeof kinds)[number];
  available: boolean;
  is_default: boolean;
  in_use: boolean;
  external: Destination | null;
  root: string | null;
};
export type StorageSettings = {
  revision: string;
  can_add_s3: boolean;
  roots: string[];
  locations: StorageLocation[];
};
export type Credentials = { access_key_id: string; secret_access_key: string };
export type StorageUpdate =
  | { action: "make_default" | "remove"; id: string }
  | { action: "rename"; id: string; name: string }
  | ({ action: "rotate"; id: string } & Credentials)
  | { action: "add_filesystem"; name: string; root: string }
  | ({ action: "add_s3"; name: string } & Destination & Credentials);

export class StorageConflict extends Error {}
export class StorageInvalid extends Error {}

function isDestination(value: Partial<Destination> | null | undefined): value is Destination {
  if (value == null) return false;
  const { endpoint, bucket, region } = value;
  return (
    (endpoint === null || typeof endpoint === "string") && [bucket, region].every((part) => typeof part === "string")
  );
}

async function request(options: RequestInit): Promise<StorageSettings> {
  const response = await fetch(path, { credentials: "same-origin", redirect: "error", ...options });
  if (response.status !== 200) throw storageError(response.status, options.method);
  const data: Partial<StorageSettings> | null = await response.json();
  if (!isStorageSettings(data)) throw new Error("Unexpected project storage response");
  return data;
}

function storageError(status: number, method?: string) {
  if (method === "PUT") {
    if (status === 409) return new StorageConflict();
    if (status === 422) return new StorageInvalid();
  }
  // An upstream error can contain request data. Never display its body.
  return new Error(`Project storage request failed (${status})`);
}

function isList<T>(values: T[] | undefined, valid: (value: T) => boolean) {
  return Array.isArray(values) && values.every(valid);
}

function isStorageSettings(data: Partial<StorageSettings> | null): data is StorageSettings {
  return (
    typeof data?.revision === "string" &&
    typeof data.can_add_s3 === "boolean" &&
    isList(data.roots, (root) => typeof root === "string") &&
    isList(data.locations, isLocation)
  );
}

function isLocation(location: Partial<StorageLocation> | null) {
  if (!location) return false;
  const { available, is_default, in_use } = location;
  return (
    hasLocationIdentity(location) &&
    [available, is_default, in_use].every((flag) => typeof flag === "boolean") &&
    hasLocationDestination(location)
  );
}

function hasLocationIdentity({ id, name, kind }: Partial<StorageLocation>) {
  return typeof id === "string" && typeof name === "string" && kinds.some((value) => value === kind);
}

function hasLocationDestination({ external, root }: Partial<StorageLocation>) {
  return (external === null || isDestination(external)) && (root === null || typeof root === "string");
}

export function useStorageSettings(enabled = true) {
  const [client] = useState(() => new QueryClient({ defaultOptions: { queries: { retry: false } } }));
  const query = useQuery(
    {
      queryKey: key,
      enabled,
      queryFn: ({ signal }) => request({ signal }),
      refetchOnWindowFocus: false,
      refetchOnReconnect: false,
    },
    client,
  );

  async function save(update: StorageUpdate & { revision: string }) {
    const saved = await request({
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(update),
    });
    client.setQueryData(key, saved);
  }

  return { ...query, save, reload: async () => (await query.refetch()).isSuccess };
}

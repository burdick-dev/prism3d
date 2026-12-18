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
  requireSuccess(response, options.method);
  const data: Partial<StorageSettings> | null = await response.json();
  if (!isStorageSettings(data)) throw new Error("Unexpected project storage response");
  return data;
}

function requireSuccess(response: Response, method?: string) {
  if (response.status === 200) return;
  if (method === "PUT" && response.status === 409) throw new StorageConflict();
  if (method === "PUT" && response.status === 422) throw new StorageInvalid();
  // An upstream error can contain request data. Never display its body.
  throw new Error(`Project storage request failed (${response.status})`);
}

function isStorageSettings(data: Partial<StorageSettings> | null): data is StorageSettings {
  if (!data) return false;
  const { revision, can_add_s3, roots, locations } = data;
  return (
    typeof revision === "string" &&
    typeof can_add_s3 === "boolean" &&
    Array.isArray(roots) &&
    roots.every((root) => typeof root === "string") &&
    Array.isArray(locations) &&
    locations.every(isLocation)
  );
}

function isLocation(location: Partial<StorageLocation> | null) {
  if (!location) return false;
  const { id, name, kind, available, is_default, in_use, external, root } = location;
  return (
    typeof id === "string" &&
    typeof name === "string" &&
    kinds.some((value) => value === kind) &&
    [available, is_default, in_use].every((flag) => typeof flag === "boolean") &&
    (external === null || isDestination(external)) &&
    (root === null || typeof root === "string")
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

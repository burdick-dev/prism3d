import type { StorageSettings, StorageUpdate } from "./requests";

export type StorageChoice = StorageUpdate["mode"];
export type StorageDraft = {
  mode?: StorageChoice;
  endpoint: string;
  bucket: string;
  region: string;
  access_key_id: string;
  secret_access_key: string;
};

export function fromSaved({ mode, external }: StorageSettings): StorageDraft {
  return {
    mode: mode === "bundled" || mode === "external" ? mode : undefined,
    endpoint: external?.endpoint ?? "",
    bucket: external?.bucket ?? "",
    region: external?.region ?? "us-east-1",
    access_key_id: "",
    secret_access_key: "",
  };
}

export function storageUpdate(settings: StorageSettings, draft: StorageDraft): StorageUpdate | null {
  if (draft.mode === "bundled") {
    if (settings.destination_locked || settings.mode === "bundled") return null;
    return { revision: settings.revision, mode: "bundled" };
  }
  return draft.mode === "external" ? externalUpdate(settings, draft) : null;
}

function externalUpdate(settings: StorageSettings, draft: StorageDraft): StorageUpdate | null {
  const { endpoint, bucket, region, access_key_id, secret_access_key } = draft;
  const { revision, destination_locked } = settings;
  if (!access_key_id.trim() || !secret_access_key.trim()) return null;
  const destination = destination_locked
    ? settings.external
    : { endpoint: endpoint.trim() || null, bucket: bucket.trim(), region: region.trim() };
  if (!destination?.bucket || !destination.region) return null;
  return { revision, mode: "external", ...destination, access_key_id, secret_access_key };
}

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
  switch (draft.mode) {
    case "bundled":
      return bundledUpdate(settings);
    case "external":
      return externalUpdate(settings, draft);
    default:
      return null;
  }
}

function bundledUpdate({ destination_locked, mode, revision }: StorageSettings): StorageUpdate | null {
  if (destination_locked || mode === "bundled") return null;
  return { revision, mode: "bundled" };
}

function externalUpdate(settings: StorageSettings, draft: StorageDraft): StorageUpdate | null {
  const { access_key_id, secret_access_key } = draft;
  const { revision, destination_locked } = settings;
  const destination = destination_locked ? settings.external : draftDestination(draft);
  if (!destination) return null;
  const required = [destination.bucket, destination.region, access_key_id.trim(), secret_access_key.trim()];
  if (!required.every(Boolean)) return null;
  return { revision, mode: "external", ...destination, access_key_id, secret_access_key };
}

function draftDestination({ endpoint, bucket, region }: StorageDraft) {
  return { endpoint: endpoint.trim() || null, bucket: bucket.trim(), region: region.trim() };
}

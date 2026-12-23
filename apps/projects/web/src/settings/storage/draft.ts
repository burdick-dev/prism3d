import type { Credentials, StorageUpdate } from "./data";

export type BucketDraft = Credentials & { name: string; endpoint: string; bucket: string; region: string };

export const emptyBucket = {
  endpoint: "",
  bucket: "",
  region: "us-east-1",
  access_key_id: "",
  secret_access_key: "",
};

export function connectionUpdate(draft: BucketDraft, id?: string): StorageUpdate | null {
  const { access_key_id, secret_access_key } = draft;
  if (!access_key_id.trim() || !secret_access_key.trim()) return null;
  if (id !== undefined) return { action: "rotate", id, access_key_id, secret_access_key };
  const name = draft.name.trim();
  const bucket = draft.bucket.trim();
  const region = draft.region.trim();
  if (!name || !bucket || !region) return null;
  return {
    action: "add_s3",
    name,
    endpoint: draft.endpoint.trim() || null,
    bucket,
    region,
    access_key_id,
    secret_access_key,
  };
}

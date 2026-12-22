import { newId } from "./id";
import { getLocations, LibraryReadError, type StorageLocation } from "./library-api";
import { importScopeHeader, upload } from "./upload";

const path = "/api/projects/artifacts";

export type KeptReason = "pinned" | "library" | "print" | "unconfirmed_print" | "recorded_print";
export type PrintUpload = {
  id: string;
  uploaded_at: string;
  original: { file_name: string; sha256: string };
  state: "kept" | "unused" | "discarded";
  reasons: KeptReason[];
  removes_at: string | null;
};
export type PrintUploads = { scope: string; uploads: PrintUpload[] };

export async function getUploads(signal: AbortSignal): Promise<PrintUploads> {
  const response = await fetch(path, { signal, cache: "no-store" });
  if (!response.ok) throw new LibraryReadError(response.status);
  const { artifacts } = await response.json();
  return { scope: response.headers.get(importScopeHeader) ?? "", uploads: artifacts };
}

const unconfirmed = "Couldn't confirm the change. Try again.";

async function message(response: Response, fallback: string) {
  const reply = await response.json().catch(() => null);
  return typeof reply?.error === "string" ? reply.error : fallback;
}

export type Change = { discarded: boolean } | { pinned: boolean };

/** Safe to repeat: the service keeps the first deadline for the same choice. */
export async function changeUpload(id: string, change: Change) {
  const action = "pinned" in change ? "pin" : "retention";
  const response = await fetch(`${path}/${encodeURIComponent(id)}/${action}`, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(change),
    signal: AbortSignal.timeout(30_000),
  }).catch(() => {
    throw new Error(unconfirmed);
  });
  if (!response.ok) throw new Error(await message(response, unconfirmed));
}

/** The service refused the file. Sending the same one again would not help. */
export class UploadRefused extends Error {}

/** Retry with the same attempt. A lost response must not leave two uploads. */
export type Attempt = { id: string; file: File; scope: string; location?: StorageLocation };

export function newAttempt(file: File, scope: string): Attempt {
  return { id: newId(), file, scope };
}

async function defaultLocation() {
  const locations = await getLocations(AbortSignal.timeout(30_000)).catch(() => []);
  const location = locations.find(({ is_default, available }) => is_default && available);
  if (!location) throw new Error("Couldn't reach the workshop's storage location.");
  return location;
}

export async function sendUpload(attempt: Attempt) {
  attempt.location ??= await defaultLocation();
  const body = new FormData();
  body.set("upload_id", attempt.id);
  body.set("location_id", attempt.location.id);
  body.set("file", attempt.file);
  const fallback = "The connection was lost.";
  const response = await upload(path, body, fallback, attempt.scope);
  if (response.ok) return;
  const reason = await message(response, fallback);
  throw response.status < 500 && response.status !== 408 ? new UploadRefused(reason) : new Error(reason);
}

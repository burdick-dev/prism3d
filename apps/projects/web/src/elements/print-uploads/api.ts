import type { Mutation, RequestContext, Resource } from "@prism3d/shared/runtime";
import { newId } from "../../screen/id";
import { LibraryReadError, readDestinations, type StorageLocation } from "../../screen/library";
import { json, projectsOwner } from "../../screen/owner";
import { importScopeHeader, upload } from "../../screen/upload";

const path = "artifacts";
const listKey = ["print-uploads"] as const;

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
export type Change = { discarded: boolean } | { pinned: boolean };
export type Attempt = { id: string; file: File; scope: string; location?: StorageLocation };

export const newAttempt = (file: File, scope: string): Attempt => ({ id: newId(), file, scope });

export function uploadsResource(visit: string, check: number): Resource<PrintUploads> {
  return {
    owner: projectsOwner,
    key: [...listKey, visit, check],
    async read({ request, session }) {
      if (session.access.role === "guest") throw new LibraryReadError(401);
      const response = await request(path);
      if (!response.ok) throw new LibraryReadError(response.status);
      const { artifacts }: { artifacts: PrintUpload[] } = await response.json();
      return { scope: response.headers.get(importScopeHeader) ?? "", uploads: artifacts };
    },
  };
}

export class UploadRefused extends Error {}

const unconfirmed = "Couldn't confirm the change. Try again.";
const uploadFallback = "The connection was lost.";

async function message(response: Response, fallback: string) {
  const reply = await response.json().catch(() => null);
  return typeof reply?.error === "string" ? reply.error : fallback;
}

type Outcome = { error?: Error };

export const changeUpload: Mutation<{ id: string; change: Change }, Outcome> = {
  owner: projectsOwner,
  record: ({ id }) => [...listKey, id],
  async write({ id, change }, context) {
    const action = "pinned" in change ? "pin" : "retention";
    const response = await context
      .request(`${path}/${encodeURIComponent(id)}/${action}`, {
        ...json("PUT", change),
        signal: AbortSignal.timeout(30_000),
      })
      .catch(() => undefined);
    return response?.ok ? {} : { error: new Error(response ? await message(response, unconfirmed) : unconfirmed) };
  },
  effects(_outcome, _input, cache) {
    cache.invalidate(listKey);
  },
};

async function defaultLocation(context: RequestContext) {
  const locations = await readDestinations(context, AbortSignal.timeout(30_000)).catch(() => []);
  const location = locations.find(({ is_default, available }) => is_default && available);
  if (!location) throw new Error("Couldn't reach the workshop's storage location.");
  return location;
}

async function send(attempt: Attempt, context: RequestContext): Promise<Outcome> {
  attempt.location ??= await defaultLocation(context);
  const body = new FormData();
  body.set("upload_id", attempt.id);
  body.set("location_id", attempt.location.id);
  body.set("file", attempt.file);
  const response = await upload(context, path, body, uploadFallback, attempt.scope);
  if (response.ok) return {};
  const reason = await message(response, uploadFallback);
  return { error: response.status < 500 && response.status !== 408 ? new UploadRefused(reason) : new Error(reason) };
}

export const sendUpload: Mutation<Attempt, Outcome> = {
  owner: projectsOwner,
  record: ({ id }) => [...listKey, id],
  write: (attempt, context) => send(attempt, context).catch((error: Error) => ({ error })),
  effects(_outcome, _input, cache) {
    cache.invalidate(listKey);
  },
};

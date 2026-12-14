// Changing a spool through the filament service (#123 step 5.3): editing, weighing, finishing
// with it, putting it back, deleting a mistake, and what it sits on. Nothing here renders.

import { loginPath } from "../../sign-in/flow";
import { read, SignedOut } from "./catalog";
import type { FilamentName, Spool, SpoolColor } from "./spools";

export type ReusableSpool = { id: string; name: string; empty_grams: number };

export type ArchiveReason = "given_away" | "damaged" | "other";

/** What the Edit spool dialog sends. Every field is sent, so a blank one clears it. */
export type SpoolEdit = {
  starting_weight_grams: number;
  empty_spool_weight_grams?: number;
  bought_on: string | null;
  seller: string | null;
  order_number: string | null;
  price: number | null;
  currency: string | null;
  lot: string | null;
  notes: string | null;
};

/** A scale reading or what is left; one of the two. */
export type Weighing = { scale_grams: number } | { remaining_grams: number };

export type UsedUpSpool = {
  id: string;
  number: number;
  color: SpoolColor | null;
  filament: FilamentName | null;
  remaining_grams: number;
  starting_grams: number;
  price: number | null;
  currency: string | null;
  archived_at: string;
  reason: ArchiveReason | null;
};

export type Changed<T> = { ok: true; value: T } | { ok: false; error: string };

const unsaved = "The change could not be saved. Try again.";

/** Sends one change. A refusal comes back with the service's words, ready to show. */
export async function send<T>(method: string, path: string, body?: unknown): Promise<Changed<T>> {
  let response: Response;
  try {
    response = await fetch(path, {
      method,
      credentials: "same-origin",
      headers: { Accept: "application/json", "Content-Type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    return { ok: false, error: unsaved };
  }
  if (response.status === 401) {
    window.location.assign(loginPath(window.location.pathname + window.location.search));
    throw new SignedOut(path);
  }
  const answer = (await response.json().catch(() => null)) as (T & { error?: string }) | null;
  if (response.ok) return { ok: true, value: answer as T };
  const refused = [404, 409, 422].includes(response.status);
  return { ok: false, error: refused && answer?.error ? answer.error : unsaved };
}

const spoolPath = (number: number) => `/api/filament/spools/${number}`;

export const editSpool = (number: number, edit: SpoolEdit) => send<Spool>("PATCH", spoolPath(number), edit);

export const weighSpool = (number: number, weighing: Weighing) =>
  send<Spool>("POST", `${spoolPath(number)}/weight`, weighing);

export const useUpSpool = (number: number) => send<Spool>("POST", `${spoolPath(number)}/used-up`, {});

export const archiveSpool = (number: number, reason: ArchiveReason) =>
  send<Spool>("POST", `${spoolPath(number)}/archive`, { reason });

export const restoreSpool = (number: number, weighing: Weighing) =>
  send<Spool>("POST", `${spoolPath(number)}/restore`, weighing);

export const deleteSpool = (number: number) => send<null>("DELETE", spoolPath(number));

export const putOnSpool = (number: number, reusableSpoolId: string) =>
  send<Spool>("PUT", `${spoolPath(number)}/holder`, { reusable_spool_id: reusableSpoolId });

export const addTag = (number: number, value: string) => send<Spool>("POST", `${spoolPath(number)}/tags`, { value });

export const removeTag = (number: number, id: string) =>
  send<Spool>("DELETE", `${spoolPath(number)}/tags/${encodeURIComponent(id)}`);

export const getReusableSpools = async () =>
  (await read<{ reusable_spools: ReusableSpool[] }>("/api/filament/reusable-spools")).reusable_spools;

export const addReusableSpool = (name: string, emptyWeightGrams: number) =>
  send<ReusableSpool>("POST", "/api/filament/reusable-spools", { name, empty_weight_grams: emptyWeightGrams });

export const getUsedUp = async () => (await read<{ spools: UsedUpSpool[] }>("/api/filament/spools/used-up")).spools;

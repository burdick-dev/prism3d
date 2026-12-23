// Changing a spool through the filament service (#123 step 5.3): editing, weighing, finishing
// with it, putting it back, deleting a mistake, and what it sits on. Nothing here renders.

import type { RequestContext } from "@prism3d/shared/runtime";
import { read } from "./catalog";
import { type PlacementReview, placementRefusal, refusalMessage, type stalePlacement } from "./placement-review";
import { answer, submit } from "./request";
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
  code: string;
  color: SpoolColor | null;
  filament: FilamentName | null;
  remaining_grams: number;
  starting_grams: number;
  price: number | null;
  currency: string | null;
  archived_at: string;
  reason: ArchiveReason | null;
  /** Where and in which order it was purchased, which My spools' search also looks in. */
  seller: string | null;
  order_number: string | null;
};

/**
 * A change's outcome. `refused` is set when the service answered that it made no change; without it
 * the change may have been made, as when the answer was lost on its way.
 */
export type Changed<T> = { ok: true; value: T } | ChangeRefusal;
export type ChangeRefusal = { ok: false; error: string; refused?: boolean; code?: typeof stalePlacement };

const unsaved = "The change could not be saved. Try again.";

/** Sends one change. A refusal comes back with the service's words, ready to show. */
export async function send<T>(
  method: string,
  path: string,
  body?: unknown,
  signal?: AbortSignal,
  review?: PlacementReview,
): Promise<Changed<T>> {
  return changed<T>(await submit(method, path, body, signal, review));
}

export async function readChanged<T>(path: string, context: RequestContext): Promise<Changed<T>> {
  return changed<T>(await answer(path, { headers: { Accept: "application/json" } }, context));
}

async function changed<T>(response: Response | null): Promise<Changed<T>> {
  if (!response) return { ok: false, error: unsaved };
  const answer: unknown = await response.json().catch(() => null);
  // The caller selects the success schema for its endpoint; only the shared refusal is inspected here.
  if (response.ok) return { ok: true, value: answer as T };
  const refused = [404, 409, 422].includes(response.status);
  const error = (refused && refusalMessage(answer)) || unsaved;
  if (placementRefusal(response.status, answer)) return { ok: false, error, refused, code: "stale_placement_review" };
  return { ok: false, error, refused };
}

const spoolPath = (code: string) => `/api/filament/spools/${code}`;

/** Grid coordinates for storage, or a numbered position for an AMS. */
export type SpotChoice = { column?: number | undefined; row?: number | undefined; position?: number };
export type Expected = { place: string; occupants: string[]; seen_at?: string; from_place?: string };

/** Null means Holding. Omitting a spot puts the spool in a place without positioning it. */
export const moveSpool = (
  code: string,
  place: string | null,
  spot: SpotChoice | null = null,
  expected?: Expected,
  review?: PlacementReview,
) => send<Spool>("PUT", `${spoolPath(code)}/place`, { place, ...spot, expected }, undefined, review);

export const returnSpool = (code: string) => send<Spool>("POST", `${spoolPath(code)}/return`);

export const editSpool = (code: string, edit: SpoolEdit) => send<Spool>("PATCH", spoolPath(code), edit);

export const weighSpool = (code: string, weighing: Weighing) =>
  send<Spool>("POST", `${spoolPath(code)}/weight`, weighing);

export const useUpSpool = (code: string) => send<Spool>("POST", `${spoolPath(code)}/used-up`, {});

export const archiveSpool = (code: string, reason: ArchiveReason) =>
  send<Spool>("POST", `${spoolPath(code)}/archive`, { reason });

export const restoreSpool = (code: string, weighing: Weighing) =>
  send<Spool>("POST", `${spoolPath(code)}/restore`, weighing);

/**
 * Deletes a spool. One with prints or drying recorded names a `replacement` they move to, and
 * whether the grams its prints took off come off the replacement too.
 */
export function deleteSpool(code: string, replacement?: { code: string; takeUsage: boolean }) {
  const query = replacement
    ? `?${new URLSearchParams({ replacement: replacement.code, take_usage: String(replacement.takeUsage) })}`
    : "";
  return send<null>("DELETE", `${spoolPath(code)}${query}`);
}

/** Removes a used-up spool from every list and picker; its page and prints stay. */
export const removeSpool = (code: string) => send<Spool>("POST", `${spoolPath(code)}/removed`);

/** Brings a removed spool back, still used up. */
export const unremoveSpool = (code: string) => send<Spool>("DELETE", `${spoolPath(code)}/removed`);

export const putOnSpool = (code: string, reusableSpoolId: string) =>
  send<Spool>("PUT", `${spoolPath(code)}/holder`, { reusable_spool_id: reusableSpoolId });

export const addTag = (code: string, value: string) => send<Spool>("POST", `${spoolPath(code)}/tags`, { value });

export const removeTag = (code: string, id: string) =>
  send<Spool>("DELETE", `${spoolPath(code)}/tags/${encodeURIComponent(id)}`);

export const getReusableSpools = async (context: RequestContext) =>
  (await read<{ reusable_spools: ReusableSpool[] }>("/api/filament/reusable-spools", context)).reusable_spools;

export function addReusableSpool(name: string, emptyWeightGrams: number) {
  return send<ReusableSpool>("POST", "/api/filament/reusable-spools", {
    name,
    empty_weight_grams: emptyWeightGrams,
  });
}

export const getUsedUp = async (context: RequestContext) =>
  (await read<{ spools: UsedUpSpool[] }>("/api/filament/spools/used-up", context)).spools;

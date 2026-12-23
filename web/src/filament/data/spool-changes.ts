// Changing a spool through the filament service (#123 step 5.3): editing, weighing, finishing
// with it, putting it back, deleting a mistake, and what it sits on. Nothing here renders.

import { type PlacementReview, placementReviewHeaders } from "../../placement-review";
import { read } from "./catalog";
import { keys, queryClient } from "./query";
import { submit } from "./request";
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
export type Changed<T> =
  | { ok: true; value: T }
  | { ok: false; error: string; refused?: boolean; code?: "stale_placement_review" };

const unsaved = "The change could not be saved. Try again.";

/** Sends one change. A refusal comes back with the service's words, ready to show. */
export async function send<T>(
  method: string,
  path: string,
  body?: unknown,
  review?: PlacementReview | null,
): Promise<Changed<T>> {
  const response = await submit(method, path, body, undefined, placementReviewHeaders(review));
  if (!response) return { ok: false, error: unsaved };
  const answer = (await response.json().catch(() => null)) as (T & { error?: string; code?: unknown }) | null;
  if (response.ok) return { ok: true, value: answer as T };
  const refused = [404, 409, 422].includes(response.status);
  const stale = response.status === 409 && answer?.code === "stale_placement_review";
  return {
    ok: false,
    error: refused && answer?.error ? answer.error : unsaved,
    refused,
    ...(stale ? { code: "stale_placement_review" } : {}),
  };
}

const spoolPath = (code: string) => `/api/filament/spools/${code}`;

/** A spot a move asks for; `column` is left out in a place with one column. An AMS has positions instead. */
export type SpotChoice = { column?: number | undefined; row?: number | undefined; position?: number };
export type Expected = { place: string; occupants: string[]; seen_at?: string; from_place?: string };

/** Moves a spool to a place; null means Holding, and no spot leaves it unpositioned. */
export const moveSpool = (
  code: string,
  place: string | null,
  spot: SpotChoice | null = null,
  expected?: Expected,
  review?: PlacementReview | null,
) => send<Spool>("PUT", `${spoolPath(code)}/place`, { place, ...spot, expected }, review);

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

export const getReusableSpools = async () =>
  (await read<{ reusable_spools: ReusableSpool[] }>("/api/filament/reusable-spools")).reusable_spools;

/**
 * Adds a reusable spool type and puts it in the list every page reads, so it shows at once and
 * only once, whether or not the list is read again.
 */
export async function addReusableSpool(name: string, emptyWeightGrams: number) {
  const saved = await send<ReusableSpool>("POST", "/api/filament/reusable-spools", {
    name,
    empty_weight_grams: emptyWeightGrams,
  });
  if (saved.ok) {
    const type = saved.value;
    // A read on its way may have been answered before the type was added: stop it, so it cannot
    // put the old list back, and read the list again after.
    await queryClient.cancelQueries({ queryKey: keys.reusableSpools });
    queryClient.setQueryData<ReusableSpool[]>(keys.reusableSpools, (list = []) =>
      list.some((known) => known.id === type.id) ? list : [...list, type],
    );
    void queryClient.invalidateQueries({ queryKey: keys.reusableSpools });
  }
  return saved;
}

export const getUsedUp = async () => (await read<{ spools: UsedUpSpool[] }>("/api/filament/spools/used-up")).spools;

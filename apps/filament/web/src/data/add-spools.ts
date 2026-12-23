// Adding spools through the filament service (#10, #123): what Add a spool and Add a custom
// spool send. Nothing here renders.

import {
  placementRefusal,
  placementReviewOf,
  refusalMessage,
  type stalePlacement,
  unreadReview,
} from "./placement-review";
import { submit } from "./request";
import type { RfidTag } from "./rfid-tags";
import type { BoughtAs } from "./spools";

/**
 * A custom spool: its values start from a catalog filament, one of your spools, or nothing, with
 * the values typed over them by key, such as `brand` or `color.hex`.
 */
export type NewCustom = {
  from: { filament: string } | { spool: string } | null;
  values: Record<string, unknown>;
};

/** What the Add a spool form sends. Empty fields are left out. */
export type NewSpools = {
  /** A catalog color; a custom spool sends `custom` instead. */
  color_id?: string;
  custom?: NewCustom;
  /** Add another like this: the spool whose own values new spools of a catalog color keep. */
  like?: string;
  count: number;
  starting_weight_grams: number;
  bought_as: BoughtAs;
  empty_spool_weight_grams?: number;
  price?: number;
  currency?: string;
  seller?: string | undefined;
  order_number?: string | undefined;
  bought_on?: string | undefined;
  lot?: string | undefined;
  nfc_tag?: string | undefined;
  /** Grams left now, when the spool is not new. */
  remaining_weight_grams?: number;
  rfid_tag?: RfidTag;
  /** The code of the place it goes in. */
  place?: string;
  /** Its position in that place, when the place is an AMS. */
  position?: number;
  size?: { weight: number; diameter: number; refill: boolean };
};

export type Added = { ok: true; codes: string[] } | { ok: false; error: string; code?: typeof stalePlacement };

const unsaved = "The spool could not be saved. Try again.";

function addedCodes(body: unknown): string[] {
  if (body === null || typeof body !== "object" || !("spools" in body) || !Array.isArray(body.spools)) return [];
  const spools: readonly unknown[] = body.spools;
  return spools.flatMap(addedCode);
}

function addedCode(spool: unknown): string[] {
  return spool !== null && typeof spool === "object" && "code" in spool && typeof spool.code === "string"
    ? [spool.code]
    : [];
}

/** Adds the spools. A refusal comes back with the service's words, ready to show. */
export async function addSpools(form: NewSpools, reviewed?: unknown): Promise<Added> {
  const review = placementReviewOf(reviewed);
  if ((reviewed !== undefined || form.rfid_tag) && review === null) return unreadReview;
  const response = await submit("POST", "/api/filament/spools", form, undefined, review ?? undefined);
  return addedAnswer(response);
}

async function addedAnswer(response: Response | null): Promise<Added> {
  if (!response) return { ok: false, error: unsaved };
  const body: unknown = await response.json().catch(() => null);
  if (response.ok) return { ok: true, codes: addedCodes(body) };
  if (placementRefusal(response.status, body))
    return { ...unreadReview, error: refusalMessage(body) || unreadReview.error };
  const refused = [409, 422].includes(response.status);
  return { ok: false, error: (refused && refusalMessage(body)) || unsaved };
}

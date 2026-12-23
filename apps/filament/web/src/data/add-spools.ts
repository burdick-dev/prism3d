// Adding spools through the filament service (#10, #123): what Add a spool and Add a custom
// spool send. Nothing here renders.

import { type PlacementReview, placementReviewHeaders, unreadPlacementReview } from "../../placement-review";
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

export type Added = { ok: true; codes: string[] } | { ok: false; error: string };

const unsaved = "The spool could not be saved. Try again.";

async function addedAnswer(response: Response | null): Promise<Added> {
  if (!response) return { ok: false, error: unsaved };
  const body = (await response.json().catch(() => null)) as {
    spools?: { code: string }[];
    error?: string;
  } | null;
  if (response.ok) return { ok: true, codes: (body?.spools ?? []).map((spool) => spool.code) };
  const refused = [409, 422].includes(response.status);
  return { ok: false, error: refused && body?.error ? body.error : unsaved };
}

/** Adds the spools. A refusal comes back with the service's words, ready to show. */
export async function addSpools(form: NewSpools, review?: PlacementReview | null): Promise<Added> {
  // Undefined means an ordinary add. Null means a slot was shown without a usable proof.
  if (review === null || (form.rfid_tag && !review)) return { ok: false, error: unreadPlacementReview };
  const response = await submit("POST", "/api/filament/spools", form, undefined, placementReviewHeaders(review));
  return addedAnswer(response);
}

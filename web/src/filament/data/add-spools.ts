// Adding spools through the filament service (#10, #123): what Add a spool and Add a custom
// spool send. Nothing here renders.

import { loginPath } from "../../sign-in/flow";
import { SignedOut } from "./catalog";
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
  seller?: string;
  order_number?: string;
  bought_on?: string;
  lot?: string;
  nfc_tag?: string;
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

/** Adds the spools. A refusal comes back with the service's words, ready to show. */
export async function addSpools(form: NewSpools): Promise<Added> {
  let response: Response;
  try {
    response = await fetch("/api/filament/spools", {
      method: "POST",
      credentials: "same-origin",
      headers: { Accept: "application/json", "Content-Type": "application/json" },
      body: JSON.stringify(form),
    });
  } catch {
    return { ok: false, error: unsaved };
  }
  if (response.status === 401) {
    window.location.assign(loginPath(window.location.pathname + window.location.search));
    throw new SignedOut("/api/filament/spools");
  }
  const body = (await response.json().catch(() => null)) as {
    spools?: { code: string }[];
    error?: string;
  } | null;
  if (response.ok) return { ok: true, codes: (body?.spools ?? []).map((spool) => spool.code) };
  const refused = response.status === 409 || response.status === 422;
  return { ok: false, error: refused && body?.error ? body.error : unsaved };
}

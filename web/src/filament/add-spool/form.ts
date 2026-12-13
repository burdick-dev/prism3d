// The Add a spool form's state, and what it sends. Nothing here renders.

import type { NewSpools } from "../data/add-spools";
import type { Color, Size } from "../data/catalog";
import type { RfidTag } from "../data/rfid-tags";
import type { BoughtAs } from "../data/spools";

export type Form = {
  size: number;
  boughtAs: BoughtAs;
  count: string;
  starting: string;
  price: string;
  seller: string;
  bought: string;
  lot: string;
  nfc: string;
  /** Grams left now, for a spool added from a printer's slot; blank for a new one. */
  remaining: string;
  /** The RFID tag a printer read, for a spool added from its slot. */
  rfid: RfidTag | null;
  /** The AMS or external holder the slot is, for a spool added from its slot. */
  placeId: string | null;
  /** The slot's position in that AMS. */
  position: number | null;
  /** Add another like this: the spool whose own values the new ones keep. */
  like?: number;
};

/** The design shows prices in dollars; a currency setting comes later. */
export const CURRENCY = "USD";

/** Today in the person's own time zone, as a date field holds it: "2026-12-11". */
export function today(now = new Date()): string {
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const date = String(now.getDate()).padStart(2, "0");
  return `${now.getFullYear()}-${month}-${date}`;
}

/** A size as Add a spool offers it. */
export type SizeChoice = Pick<Size, "weight" | "diameter" | "refill" | "empty_spool_weight">;

/** What Add a spool's sizes come from: a catalog color, or a custom spool's filament or spool. */
export type Sized = { sizes: SizeChoice[] };

/** The sizes a color is sold in, once each. */
export function sizesOf(color: Sized): SizeChoice[] {
  const seen = new Set<string>();
  return color.sizes.filter((size) => {
    const key = `${size.weight} ${size.diameter} ${size.refill}`;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

/** A new form for `color`: one spool of its first size, bought today. */
export function blank(color: Sized): Form {
  const size = sizesOf(color)[0];
  return {
    size: 0,
    boughtAs: size?.refill ? "refill" : "spool",
    count: "1",
    starting: size ? `${size.weight} g` : "",
    price: "",
    seller: "",
    bought: today(),
    lot: "",
    nfc: "",
    remaining: "",
    rfid: null,
    placeId: null,
    position: null,
  };
}

/**
 * A form for the spool in a printer's slot: its tag and place, and what is left worked out from
 * the slot's percent of the starting weight.
 */
export function fromSlot(
  color: Color,
  rfid: RfidTag | null,
  place: { id: string; position: number | null } | null,
  percent: number | null,
): Form {
  // A slot's spool starts at 1000 g when the catalog gives the color no size (decision of 2026-12-12).
  const form = { ...blank(color), ...(sizesOf(color).length ? {} : { starting: "1000 g" }) };
  const starting = amount(form.starting, "g");
  const left = percent !== null && starting !== null && !Number.isNaN(starting) ? (starting * percent) / 100 : null;
  const remaining = left === null ? "" : `${Math.round(left)} g`;
  return { ...form, rfid, placeId: place?.id ?? null, position: place?.position ?? null, remaining };
}

/** The form with another size chosen: its weight becomes the starting weight. */
export function withSize(form: Form, color: Sized, index: number): Form {
  const size = sizesOf(color)[index];
  if (!size) return form;
  return { ...form, size: index, starting: `${size.weight} g`, boughtAs: size.refill ? "refill" : form.boughtAs };
}

/**
 * The form bought another way. A size sold the other way, at the same weight and diameter, is
 * chosen with it, so the size sent always agrees with how the spool was bought.
 */
export function withBoughtAs(form: Form, color: Sized, boughtAs: BoughtAs): Form {
  const sizes = sizesOf(color);
  const current = sizes[form.size];
  const refill = boughtAs === "refill";
  if (!current || current.refill === refill) return { ...form, boughtAs };
  const index = sizes.findIndex(
    (size) => size.refill === refill && size.weight === current.weight && size.diameter === current.diameter,
  );
  return index < 0 ? { ...form, boughtAs } : { ...form, boughtAs, size: index };
}

/** The catalog's empty spool weight for the chosen size, unless a refill has none. */
export function emptySpool(form: Form, color: Sized): number | null {
  if (form.boughtAs === "refill") return null;
  return sizesOf(color)[form.size]?.empty_spool_weight ?? null;
}

/**
 * A plain decimal as typed, such as "1000 g", "1,000" or "$24.99": `null` when the field is empty,
 * and `NaN` for anything else, such as "-500" or "1e3", so it is refused rather than misread.
 */
export function amount(text: string, unit: "g" | "$"): number | null {
  let plain = text.trim().replaceAll(",", "");
  if (!plain) return null;
  if (unit === "g") plain = plain.replace(/\s*g$/i, "");
  else plain = plain.replace(/^\$\s*/, "");
  return /^\d+(\.\d+)?$|^\.\d+$/.test(plain) ? Number(plain) : Number.NaN;
}

const filled = (text: string) => text.trim() || undefined;

/**
 * The size chosen, so the spool's copy of the catalog is that size's. None when the color has no
 * sizes, or none sold the way the spool was bought: the service then works the size out.
 */
function sized(form: Form, color: Sized): Pick<NewSpools, "size"> {
  const size = sizesOf(color)[form.size];
  if (!size || size.refill !== (form.boughtAs === "refill")) return {};
  return { size: { weight: size.weight, diameter: size.diameter, refill: size.refill } };
}

/** The slot's place and its position in an AMS, for a spool added from a printer's slot. */
function placed(form: Form): Pick<NewSpools, "place_id" | "position"> {
  if (!form.placeId) return {};
  return form.position === null ? { place_id: form.placeId } : { place_id: form.placeId, position: form.position };
}

export type Checked = { ok: true; body: NewSpools } | { ok: false; error: string };

/** What to send for spools of a catalog color, or the words to show when the form cannot be sent yet. */
export function request(form: Form, color: Color): Checked {
  const checked = spoolRequest(form, color);
  if (!checked.ok) return checked;
  const like = form.like === undefined ? {} : { like: form.like };
  return { ok: true, body: { color_id: color.id, ...like, ...checked.body } };
}

/** What to send for spools of whatever `color` is, but what they are; or the words to show. */
export function spoolRequest(form: Form, color: Sized): Checked {
  // A spool from a printer's slot is one spool with one tag.
  const count = form.rfid ? 1 : Number(form.count);
  if (!Number.isInteger(count) || count < 1) return { ok: false, error: "How many must be a whole number, 1 or more." };
  const starting = amount(form.starting, "g");
  if (starting === null || Number.isNaN(starting)) return { ok: false, error: "Enter the starting weight in grams." };
  const remaining = amount(form.remaining, "g");
  if (Number.isNaN(remaining) || (remaining !== null && (remaining <= 0 || remaining > starting))) {
    return { ok: false, error: "Enter what is left in grams, more than 0 and up to the starting weight." };
  }
  const price = amount(form.price, "$");
  if (Number.isNaN(price)) return { ok: false, error: "Enter the price as a number, such as 24.99." };
  const empty = emptySpool(form, color);
  return {
    ok: true,
    body: {
      count,
      starting_weight_grams: starting,
      bought_as: form.boughtAs,
      ...(empty !== null ? { empty_spool_weight_grams: empty } : {}),
      ...(price !== null ? { price, currency: CURRENCY } : {}),
      seller: filled(form.seller),
      bought_on: filled(form.bought),
      lot: filled(form.lot),
      nfc_tag: filled(form.nfc),
      ...(remaining !== null ? { remaining_weight_grams: remaining } : {}),
      ...(form.rfid ? { rfid_tag: form.rfid } : {}),
      ...placed(form),
      ...sized(form, color),
    },
  };
}

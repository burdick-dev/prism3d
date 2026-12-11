// The Add a spool form's state, and what it sends. Nothing here renders.

import type { Colour, Size } from "../data/catalogue";
import type { BoughtAs, NewSpools } from "../data/spools";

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
};

/** The design shows prices in dollars; a currency setting comes later. */
export const CURRENCY = "USD";

/** Today in the person's own time zone, as a date field holds it: "2026-12-11". */
export function today(now = new Date()): string {
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const date = String(now.getDate()).padStart(2, "0");
  return `${now.getFullYear()}-${month}-${date}`;
}

/** The sizes a colour is sold in, once each. */
export function sizesOf(colour: Colour): Size[] {
  const seen = new Set<string>();
  return colour.sizes.filter((size) => {
    const key = `${size.weight} ${size.diameter} ${size.refill}`;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

/** A new form for `colour`: one spool of its first size, bought today. */
export function blank(colour: Colour): Form {
  const size = sizesOf(colour)[0];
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
  };
}

/** The form with another size chosen: its weight becomes the starting weight. */
export function withSize(form: Form, colour: Colour, index: number): Form {
  const size = sizesOf(colour)[index];
  if (!size) return form;
  return { ...form, size: index, starting: `${size.weight} g`, boughtAs: size.refill ? "refill" : form.boughtAs };
}

/** The catalogue's empty spool weight for the chosen size, unless a refill has none. */
export function emptySpool(form: Form, colour: Colour): number | null {
  if (form.boughtAs === "refill") return null;
  return sizesOf(colour)[form.size]?.empty_spool_weight ?? null;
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

/** What to send, or the words to show when the form cannot be sent yet. */
export function request(form: Form, colour: Colour): { ok: true; body: NewSpools } | { ok: false; error: string } {
  const count = Number(form.count);
  if (!Number.isInteger(count) || count < 1) return { ok: false, error: "How many must be a whole number, 1 or more." };
  const starting = amount(form.starting, "g");
  if (starting === null || Number.isNaN(starting)) return { ok: false, error: "Enter the starting weight in grams." };
  const price = amount(form.price, "$");
  if (Number.isNaN(price)) return { ok: false, error: "Enter the price as a number, such as 24.99." };
  const empty = emptySpool(form, colour);
  return {
    ok: true,
    body: {
      colour_id: colour.id,
      count,
      starting_weight_grams: starting,
      bought_as: form.boughtAs,
      ...(empty !== null ? { empty_spool_weight_grams: empty } : {}),
      ...(price !== null ? { price, currency: CURRENCY } : {}),
      seller: filled(form.seller),
      bought_on: filled(form.bought),
      lot: filled(form.lot),
      nfc_tag: filled(form.nfc),
    },
  };
}

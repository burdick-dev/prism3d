// The Add a spool form's state, and what it sends. Nothing here renders.

import type { Color, Size } from "../data/catalog";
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

/** The sizes a color is sold in, once each. */
export function sizesOf(color: Color): Size[] {
  const seen = new Set<string>();
  return color.sizes.filter((size) => {
    const key = `${size.weight} ${size.diameter} ${size.refill}`;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

/** A new form for `color`: one spool of its first size, bought today. */
export function blank(color: Color): Form {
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
  };
}

/** The form with another size chosen: its weight becomes the starting weight. */
export function withSize(form: Form, color: Color, index: number): Form {
  const size = sizesOf(color)[index];
  if (!size) return form;
  return { ...form, size: index, starting: `${size.weight} g`, boughtAs: size.refill ? "refill" : form.boughtAs };
}

/** The catalog's empty spool weight for the chosen size, unless a refill has none. */
export function emptySpool(form: Form, color: Color): number | null {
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

/** What to send, or the words to show when the form cannot be sent yet. */
export function request(form: Form, color: Color): { ok: true; body: NewSpools } | { ok: false; error: string } {
  const count = Number(form.count);
  if (!Number.isInteger(count) || count < 1) return { ok: false, error: "How many must be a whole number, 1 or more." };
  const starting = amount(form.starting, "g");
  if (starting === null || Number.isNaN(starting)) return { ok: false, error: "Enter the starting weight in grams." };
  const price = amount(form.price, "$");
  if (Number.isNaN(price)) return { ok: false, error: "Enter the price as a number, such as 24.99." };
  const empty = emptySpool(form, color);
  return {
    ok: true,
    body: {
      color_id: color.id,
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

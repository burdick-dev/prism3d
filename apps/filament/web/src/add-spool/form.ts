import type { NewSpools } from "../data/add-spools";
import type { Color, Size } from "../data/catalog";
import { type PlacementReview, placementReviewOf } from "../data/placement-review";
import { type RfidTag, slotName, tagOfSlot, type UnlinkedSlot } from "../data/rfid-tags";
import type { BoughtAs } from "../data/spools";

export type Form = {
  size: number;
  boughtAs: BoughtAs;
  count: string;
  starting: string;
  price: string;
  seller: string;
  orderNumber: string;
  bought: string;
  lot: string;
  nfc: string;
  remaining: string;
  rfid: RfidTag | null;
  placementReview?: PlacementReview | null;
  pickedSlot?: string;
  place: string | null;
  position: number | null;
  like?: string;
};

/** Today in the person's own time zone, as a date field holds it. */
export function today(now = new Date()): string {
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const date = String(now.getDate()).padStart(2, "0");
  return `${now.getFullYear()}-${month}-${date}`;
}

export type SizeChoice = Pick<Size, "weight" | "diameter" | "refill" | "empty_spool_weight">;
export type Sized = { sizes: SizeChoice[] };

/** The sizes sold, once each. */
export function sizesOf(color: Sized): SizeChoice[] {
  const seen = new Set<string>();
  return color.sizes.filter((size) => {
    const key = `${size.weight} ${size.diameter} ${size.refill}`;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

export function blank(color: Sized): Form {
  const size = sizesOf(color)[0];
  return {
    size: 0,
    boughtAs: size?.refill ? "refill" : "spool",
    count: "1",
    starting: size ? `${size.weight} g` : "",
    price: "",
    seller: "",
    orderNumber: "",
    bought: today(),
    lot: "",
    nfc: "",
    remaining: "",
    rfid: null,
    place: null,
    position: null,
  };
}

/** Keep the reported tag and its proof together when the person picks it for a catalog add. */
export function pickedTag(slot: UnlinkedSlot): Partial<Form> | null {
  const placementReview = placementReviewOf(slot.placement_review);
  return placementReview === null
    ? null
    : { rfid: tagOfSlot(slot), placementReview, pickedSlot: slotName(slot.place, slot.position), count: "1" };
}

/** A slot's spool starts at 1000 g when the catalog gives the color no size. */
export function fromSlot(
  color: Color,
  rfid: RfidTag | null,
  place: { code: string; position: number | null } | null,
  percent: number | null,
): Form {
  const form = { ...blank(color), ...(sizesOf(color).length ? {} : { starting: "1000 g" }) };
  const starting = amount(form.starting, "g");
  const left = percent !== null && starting !== null && Number.isFinite(starting) ? (starting * percent) / 100 : null;
  const remaining = left === null ? "" : `${Math.round(left)} g`;
  return { ...form, rfid, place: place?.code ?? null, position: place?.position ?? null, remaining };
}

export function withSize(form: Form, color: Sized, index: number): Form {
  const size = sizesOf(color)[index];
  if (!size) return form;
  return { ...form, size: index, starting: `${size.weight} g`, boughtAs: size.refill ? "refill" : form.boughtAs };
}

/** Choose a matching size sold the other way, if the catalog has one. */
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

export function emptySpool(form: Form, color: Sized): number | null {
  if (form.boughtAs === "refill") return null;
  return sizesOf(color)[form.size]?.empty_spool_weight ?? null;
}

/** A typed decimal or `NaN` for an invalid field; `null` means not filled in. */
export function amount(text: string, unit: "g" | "$"): number | null {
  let plain = text.trim().replaceAll(",", "");
  if (!plain) return null;
  if (unit === "g") plain = plain.replace(/\s*g$/i, "");
  else plain = plain.replace(/^\$\s*/, "");
  return /^\d+(\.\d+)?$|^\.\d+$/.test(plain) ? Number(plain) : Number.NaN;
}

const filled = (text: string) => text.trim() || undefined;

function sized(form: Form, color: Sized): Pick<NewSpools, "size"> {
  const size = sizesOf(color)[form.size];
  if (!size || size.refill !== (form.boughtAs === "refill")) return {};
  return { size: { weight: size.weight, diameter: size.diameter, refill: size.refill } };
}

function placed(form: Form): Pick<NewSpools, "place" | "position"> {
  if (!form.place) return {};
  return form.position === null ? { place: form.place } : { place: form.place, position: form.position };
}

export type Checked = { ok: true; body: NewSpools } | { ok: false; error: string; field?: keyof Form };

export function request(form: Form, color: Color): Checked {
  const checked = spoolRequest(form, color);
  if (!checked.ok) return checked;
  const like = form.like === undefined ? {} : { like: form.like };
  return { ok: true, body: { color_id: color.id, ...like, ...checked.body } };
}

function howMany(form: Form): number | null {
  const count = form.rfid ? 1 : Number(form.count);
  return Number.isInteger(count) && count >= 1 ? count : null;
}

function weighed(
  empty: number | null,
  remaining: number | null,
): Pick<NewSpools, "empty_spool_weight_grams" | "remaining_weight_grams"> {
  return {
    ...(empty !== null ? { empty_spool_weight_grams: empty } : {}),
    ...(remaining !== null ? { remaining_weight_grams: remaining } : {}),
  };
}

export function spoolRequest(form: Form, color: Sized): Checked {
  const count = howMany(form);
  if (count === null) return { ok: false, field: "count", error: "How many must be a whole number, 1 or more." };
  const starting = amount(form.starting, "g");
  if (starting === null || Number.isNaN(starting)) {
    return { ok: false, field: "starting", error: "Enter the starting weight in grams." };
  }
  const remaining = amount(form.remaining, "g");
  if (!(remaining === null || (remaining > 0 && remaining <= starting))) {
    return {
      ok: false,
      field: "remaining",
      error: "Enter what is left in grams, more than 0 and up to the starting weight.",
    };
  }
  const price = amount(form.price, "$");
  if (Number.isNaN(price)) return { ok: false, field: "price", error: "Enter the price as a number, such as 24.99." };
  return {
    ok: true,
    body: {
      count,
      starting_weight_grams: starting,
      bought_as: form.boughtAs,
      seller: filled(form.seller),
      order_number: filled(form.orderNumber),
      bought_on: filled(form.bought),
      lot: filled(form.lot),
      nfc_tag: filled(form.nfc),
      ...weighed(emptySpool(form, color), remaining),
      ...(price === null ? {} : { price, currency: "USD" }),
      ...(form.rfid ? { rfid_tag: form.rfid } : {}),
      ...placed(form),
      ...sized(form, color),
    },
  };
}

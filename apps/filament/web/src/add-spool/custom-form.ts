import type { NewCustom } from "../data/add-spools";
import type { Filament } from "../data/catalog";
import type { SpoolValues, Values } from "../data/spool-details";
import type { Spool } from "../data/spools";
import { type Field, parse, resultField, SECTIONS, textOf } from "../spool-page/details-form";
import { blank, type Checked, type Form, type SizeChoice, type Sized, sizesOf, spoolRequest } from "./form";

export type Start = { kind: "filament"; id: string } | { kind: "spool"; code: string } | { kind: "blank" };

function field(key: string): Field {
  const found = SECTIONS.flatMap((section) => section.fields).find((each) => each.key === key);
  if (!found) throw new Error(`Missing custom spool field: ${key}`);
  return found;
}

const DIAMETER = field("size.diameter");

export const MAIN = [
  "brand",
  "filament.name",
  "filament.material",
  "size.diameter",
  "color.name",
  "color.hex",
  "color.transmission_distance",
].map(field);

export const MORE = ["filament.nozzle", "filament.bed", "filament.chamber", "filament.drying", "filament.density"].map(
  field,
);

const unknownSize = { weight: null, diameter: null, refill: null, empty_spool_weight: null };

export const BLANK: Values = {
  brand: "",
  filament: {
    name: "",
    material: "",
    diameters: [],
    density: null,
    nozzle: null,
    bed: null,
    chamber: null,
    drying: null,
    datasheet: [],
  },
  color: { name: "", hex: null, hexes: [], transmission_distance: null },
  sizes: [],
  size: { ...unknownSize, diameter: 1.75 },
};

/** Everything from the catalog, without a color, in the first diameter. */
export function valuesOfFilament(filament: Filament): Values {
  const { name, material, diameters, density, nozzle, bed, chamber, drying, datasheet } = filament;
  return {
    ...BLANK,
    brand: filament.brand.name,
    filament: { name, material, diameters, density, nozzle, bed, chamber, drying, datasheet },
    sizes: filament.sizes,
    size: { ...unknownSize, diameter: diameters[0] ?? 1.75 },
  };
}

/** Offer the sizes sold, or the spool's known size. */
export function sizedOf(values: Values): Sized {
  const known = (values.sizes.length ? values.sizes : [values.size]).filter(
    (size): size is SizeChoice => size.weight !== null && size.diameter !== null && size.refill !== null,
  );
  return { sizes: known };
}

export function formOf(values: Values, spool: Spool | null): Form {
  const sized = sizedOf(values);
  const form = blank(sized);
  if (!spool?.bought_as) return form;
  const at = sizesOf(sized).findIndex(
    (size) => size.weight === values.size.weight && size.refill === values.size.refill,
  );
  return { ...form, size: Math.max(0, at), boughtAs: spool.bought_as, starting: `${spool.starting_grams} g` };
}

/** Add another like this also keeps the seller, order and price. */
export function likeForm(loaded: SpoolValues, spool: Spool): Form {
  return {
    ...formOf(loaded.values, spool),
    seller: spool.seller ?? "",
    orderNumber: spool.order_number ?? "",
    price: spool.price ?? "",
  };
}

export const resultsOf = (values: Values): Field[] => values.filament.datasheet.map(resultField);

const fieldsOf = (values: Values) => [...MAIN, ...MORE, ...resultsOf(values)];

export function textsOf(values: Values): Record<string, string> {
  return Object.fromEntries(fieldsOf(values).map((each) => [each.key, textOf(each, values)]));
}

/** Only values edited by the person are sent; diameter is part of the size. */
function typedValues(base: Values, typed: Record<string, string>) {
  const values: Record<string, unknown> = {};
  let error: string | null = null;
  for (const each of fieldsOf(base)) {
    const text = typed[each.key] ?? textOf(each, base);
    if (each === DIAMETER || text === textOf(each, base)) continue;
    const parsed = parse(each, text, base);
    if (parsed.ok) values[each.key] = parsed.value;
    else error ??= parsed.error;
  }
  return { values, error };
}

const fromOf = (start: Start) =>
  start.kind === "filament" ? { filament: start.id } : start.kind === "spool" ? { spool: start.code } : null;

/** Invalid drafts can still preview the fields that are valid. */
export function customPreview(base: Values, typed: Record<string, string>, start: Start): NewCustom {
  return { from: fromOf(start), values: typedValues(base, typed).values };
}

export function customRequest(form: Form, base: Values, typed: Record<string, string>, start: Start): Checked {
  const { values, error } = typedValues(base, typed);
  if (error) return { ok: false, error };
  const diameter = parse(DIAMETER, typed[DIAMETER.key] ?? textOf(DIAMETER, base), base);
  if (!diameter.ok) return diameter;
  if (typeof diameter.value !== "number") return { ok: false, error: "Enter the diameter in millimeters." };
  const sized = sizedOf(base);
  const checked = spoolRequest(form, sized);
  if (!checked.ok) return checked;
  const chosen = sizesOf(sized)[form.size];
  const size = {
    weight: chosen?.weight ?? checked.body.starting_weight_grams,
    diameter: diameter.value,
    refill: form.boughtAs === "refill",
  };
  return { ok: true, body: { ...checked.body, size, custom: { from: fromOf(start), values } } };
}

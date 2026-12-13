// Add a custom spool's values (Figma 298:2778): what they start from, the fields they are typed
// in, and what Save sends. Nothing here renders.

import type { Filament } from "../data/catalog";
import type { SpoolValues, Values } from "../data/spool-details";
import type { Spool } from "../data/spools";
import { type Field, parse, SECTIONS, textOf } from "../spool-page/details-form";
import { blank, type Checked, type Form, type SizeChoice, type Sized, sizesOf, spoolRequest } from "./form";

/** What a custom spool's values start from: a catalog filament, one of your spools, or nothing. */
export type Start = { kind: "filament"; id: string } | { kind: "spool"; number: number } | { kind: "blank" };

const field = (key: string) => SECTIONS.flatMap((section) => section.fields).find((each) => each.key === key) as Field;

const DIAMETER = field("size.diameter");

/** The fields Filament and colour shows. */
export const MAIN: Field[] = [
  "brand",
  "filament.name",
  "filament.material",
  "size.diameter",
  "color.name",
  "color.hex",
  "color.transmission_distance",
].map(field);

/** The fields More details unfolds: temperatures, drying and density. */
export const MORE: Field[] = [
  "filament.nozzle",
  "filament.bed",
  "filament.chamber",
  "filament.drying",
  "filament.density",
].map(field);

const unknownSize = { weight: null, diameter: null, refill: null, empty_spool_weight: null };

/** Nothing yet, for a brand or filament the catalog does not have: 1.75 mm, the usual diameter. */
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

/** Everything the catalog has for `filament`, without a color, in its first diameter. */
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

/** The sizes `values` offer: the ones sold, else the one a spool is, when its every part is known. */
export function sizedOf(values: Values): Sized {
  const known = (values.sizes.length ? values.sizes : [values.size]).filter(
    (size): size is SizeChoice => size.weight !== null && size.diameter !== null && size.refill !== null,
  );
  return { sizes: known };
}

/** A new form for `values`; one of your spools also gives how it was bought and its starting weight. */
export function formOf(values: Values, spool: Spool | null): Form {
  const sized = sizedOf(values);
  const form = blank(sized);
  if (!spool) return form;
  const at = sizesOf(sized).findIndex(
    (size) => size.weight === values.size.weight && size.refill === values.size.refill,
  );
  return { ...form, size: Math.max(0, at), boughtAs: spool.bought_as, starting: `${spool.starting_grams} g` };
}

/** Add another like this: also its seller and price. */
export function likeForm(loaded: SpoolValues, spool: Spool): Form {
  return { ...formOf(loaded.values, spool), seller: spool.seller ?? "", price: spool.price ?? "" };
}

/** Each field's text for `values`. */
export function textsOf(values: Values): Record<string, string> {
  return Object.fromEntries([...MAIN, ...MORE].map((each) => [each.key, textOf(each, values)]));
}

const fromOf = (start: Start) =>
  start.kind === "filament" ? { filament: start.id } : start.kind === "spool" ? { spool: start.number } : null;

/**
 * What Save sends: the form as Add a spool sends it, in the size chosen in the diameter typed, and
 * each value typed differently from what it started as.
 */
export function customRequest(form: Form, base: Values, typed: Record<string, string>, start: Start): Checked {
  const values: Record<string, unknown> = {};
  for (const each of [...MAIN, ...MORE]) {
    const text = typed[each.key] ?? textOf(each, base);
    if (each === DIAMETER || text === textOf(each, base)) continue;
    const parsed = parse(each, text, base);
    if (!parsed.ok) return parsed;
    values[each.key] = parsed.value;
  }
  const diameter = parse(DIAMETER, typed[DIAMETER.key] ?? textOf(DIAMETER, base), base);
  if (!diameter.ok) return diameter;
  const sized = sizedOf(base);
  const checked = spoolRequest(form, sized);
  if (!checked.ok) return checked;
  const chosen = sizesOf(sized)[form.size];
  const size = {
    weight: chosen?.weight ?? checked.body.starting_weight_grams,
    diameter: diameter.value as number,
    refill: form.boughtAs === "refill",
  };
  return { ok: true, body: { ...checked.body, size, custom: { from: fromOf(start), values } } };
}

// Importing spools from a Spoolman or 3D Filament Profiles export (#123 step 8): the preview the
// four steps show, the person's choices, and what Import sends. Nothing here renders.

import { holderOf, presetRefill, type RefillChoice } from "./import-refills";
import { send } from "./spool-changes";

export type ImportSource = "spoolman" | "filament_profiles";

export const sourceNames: Record<ImportSource, string> = {
  spoolman: "Spoolman",
  filament_profiles: "3D Filament Profiles",
};

export type ColorChoice = {
  id: string;
  filament_id: string;
  brand: string;
  filament: string;
  material: string | null;
  color: string | null;
  hex: string | null;
};

export type Match =
  | { kind: "matched"; color: ColorChoice; by: "maker_code" | "names" }
  | { kind: "choose"; colors: ColorChoice[] }
  | { kind: "filament_only"; filament_id: string }
  | { kind: "not_in_catalog" };

export type ImportFilament = {
  key: string;
  brand: string | null;
  product: string | null;
  material: string | null;
  color_name: string | null;
  maker_color_code: string | null;
  hexes: string[];
  spools: number;
  source_ids: string[];
  match: Match;
};

export type Value = string | number;

export type Differing = {
  field: string;
  choices: { value: Value; spools: number; source_ids: string[]; preselected: boolean }[];
};

export type ReusableType = { id: string; name: string; empty_grams: number };

export type RefillWeight = {
  empty_grams: number | null;
  refills: number;
  source_ids: string[];
  reusable_spools: ReusableType[];
};

export type PlaceRef = { code: string; name: string; kind: string };

export type Location = { text: string; spools: number } & (
  | { kind: "yours"; place: PlaceRef }
  | { kind: "close"; places: PlaceRef[] }
  | { kind: "new" }
  | { kind: "on_printer" }
);

export type Duplicate = { source_id: string; yours: { code: string; grams: number }[] };

export type Preview = {
  file: {
    source: ImportSource;
    spools: number;
    filaments: number;
    used_up: number;
    /** The used-up spools' ids in the file. */
    used_up_ids: string[];
    prices: { priced: number; without_currency: number; currency: string | null };
  };
  filaments: ImportFilament[];
  differences: { filament: string; values: Differing[] }[];
  refills: RefillWeight[];
  places: { locations: Location[]; printer_destination: PlaceRef | null; not_placed: number };
  already_here: { source_id: string; code: string; reason: "imported" | "tag" }[];
  /** Spools like ones you added by hand: your codes, each with the weight it shares. */
  likely_duplicates: Duplicate[];
  summary: {
    matched_filaments: number;
    matched_spools: number;
    to_match_filaments: number;
    to_match_spools: number;
    places_to_check: number;
    places_to_create: number;
    already_here: number;
  };
};

/** A location's choice, as the import takes it. */
export type PlaceChoice = { place: string } | { create: true; name?: string | undefined } | { not_placed: true };

/** The person's choices, kept while they move between the steps. */
export type Draft = {
  currency: string;
  usedUp: boolean;
  /** By filament key: a catalog color's id, "custom", or "skip" to leave its spools out. */
  filaments: Record<string, string>;
  /** By filament key and field: the index of the chosen value. */
  differences: Record<string, Record<string, number>>;
  /** By empty weight: one of your reusable spool types, or a name for a new one. */
  refills: Record<string, RefillChoice>;
  places: Record<string, PlaceChoice>;
  /** Where spools on a printer go: one of your places, or "" for Holding. */
  onPrinter: string;
  /** Likely duplicates unticked, by their id in the file. */
  skip: string[];
};

export type Added = { spools: number; codes: string[] };

/** Keep exact matches. Never create a shelf or guess where a printer's spools went. */
export function draftOf(preview: Preview): Draft {
  const refills = weighed(preview).map((refill): [string, RefillChoice] => [
    `${refill.empty_grams}`,
    presetRefill(refill.reusable_spools),
  ]);
  const places = preview.places.locations
    .filter((location) => location.kind === "new" || location.kind === "close")
    .map((location): [string, PlaceChoice] => [location.text, { not_placed: true }]);
  return {
    currency: preview.file.prices.currency ?? "USD",
    usedUp: true,
    filaments: keyed([]),
    differences: keyed([]),
    refills: keyed(refills),
    places: keyed(places),
    onPrinter: "",
    skip: [],
  };
}

/**
 * A record keyed by the file's or the person's text. It has no prototype, so a location named
 * "__proto__" is a key like any other.
 */
export function keyed<T>(entries: Iterable<readonly [string, T]>): Record<string, T> {
  return Object.assign(Object.create(null), Object.fromEntries(entries));
}

/** `record`, as a keyed record, with `key` set to `value`. */
export const put = <T>(record: Record<string, T>, key: string, value: T): Record<string, T> =>
  keyed([...Object.entries(record), [key, value]]);

/** Refills the file gives an empty-spool weight, which become reusable spool types. */
export const weighed = (preview: Preview) =>
  preview.refills.filter((refill): refill is RefillWeight & { empty_grams: number } => refill.empty_grams !== null);

/** The import's body: the file again, with the choices that differ from the preview's presets. */
export function importBody(source: ImportSource, file: string, preview: Preview, draft: Draft) {
  const onPrinter = preview.places.locations.some((location) => location.kind === "on_printer");
  return {
    source,
    file,
    ...(preview.file.prices.without_currency > 0 ? { currency: draft.currency } : {}),
    used_up: draft.usedUp,
    filaments: filamentChoices(draft.filaments),
    differences: chosenValues(preview, draft.differences),
    refills: refillChoices(preview, draft.refills),
    places: draft.places,
    ...(onPrinter ? { on_printer: draft.onPrinter ? { place: draft.onPrinter } : { not_placed: true } } : {}),
    ...(draft.skip.length > 0 ? { skip: draft.skip } : {}),
  };
}

function filamentChoices(chosen: Record<string, string>) {
  return Object.fromEntries(Object.entries(chosen).map(([key, choice]) => [key, choiceBody(choice)]));
}

function choiceBody(choice: string) {
  if (choice === "custom") return { custom: true };
  if (choice === "skip") return { skip: true };
  return { color_id: choice };
}

function chosenValues(preview: Preview, chosen: Draft["differences"]) {
  return Object.fromEntries(
    preview.differences
      .filter((difference) => chosen[difference.filament])
      .map((difference) => {
        const fields = chosen[difference.filament] ?? {};
        const values = difference.values.flatMap((value) => {
          const choice = value.choices[fields[value.field] ?? -1];
          return choice ? [[value.field, choice.value]] : [];
        });
        return [difference.filament, Object.fromEntries(values)];
      }),
  );
}

function refillChoices(preview: Preview, chosen: Draft["refills"]) {
  return weighed(preview).flatMap((refill) => {
    const holder = holderOf(chosen[refill.empty_grams], refill.reusable_spools);
    return holder ? [{ empty_grams: refill.empty_grams, ...holder }] : [];
  });
}

/** "Bambu Lab PLA Metal · Iron Gray Metallic". */
export function filamentName(filament: ImportFilament): string {
  const product = [filament.brand, filament.product ?? filament.material].filter(Boolean).join(" ");
  return [product, filament.color_name].filter(Boolean).join(" · ");
}

/** A filament's swatch: its one color, or each of its colors. */
export const swatchOf = (filament: ImportFilament) => ({ hex: filament.hexes[0] ?? null, hexes: filament.hexes });

/** "Bambu Lab PLA Basic · Jade White", a catalog color as a choice reads. */
export const colorName = (color: ColorChoice) =>
  [`${color.brand} ${color.filament}`, color.color].filter(Boolean).join(" · ");

export const previewImport = (source: ImportSource, file: string, signal?: AbortSignal) =>
  send<Preview>("POST", "/api/filament/import/preview", { source, file }, signal);

export const importSpools = (body: ReturnType<typeof importBody>) => send<Added>("POST", "/api/filament/import", body);

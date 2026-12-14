// Importing spools from a Spoolman or 3D Filament Profiles export (#123 step 8): the preview the
// four steps show, the person's choices, and what Import sends. Nothing here renders.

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

export type PlaceRef = { id: string; name: string; kind: string };

export type Location = { text: string; spools: number } & (
  | { kind: "yours"; place: PlaceRef }
  | { kind: "close"; places: PlaceRef[] }
  | { kind: "new" }
  | { kind: "on_printer" }
);

export type Duplicate = { source_id: string; yours: { number: number; grams: number }[] };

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
  already_here: { source_id: string; number: number; reason: "imported" | "tag" }[];
  /** Spools like ones you added by hand: your numbers, each with the weight it shares. */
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
export type PlaceChoice = { place_id: string } | { create: true; name?: string } | { not_placed: true };

/** The person's choices, kept while they move between the steps. */
export type Draft = {
  currency: string;
  usedUp: boolean;
  /** By filament key: a catalog color's id, or "custom". */
  filaments: Record<string, string>;
  /** By filament key and field: the index of the chosen value. */
  differences: Record<string, Record<string, number>>;
  /** By empty weight: the reusable spool type's name, typed or one of yours. */
  refills: Record<string, string>;
  places: Record<string, PlaceChoice>;
  /** Where spools on a printer go: one of your places, or "" for not placed. */
  onPrinter: string;
  /** Likely duplicates unticked, by their id in the file. */
  skip: string[];
};

export type Added = { spools: number; numbers: number[] };

/** What the person has chosen before choosing anything: the preview's own presets. */
export function draftOf(preview: Preview): Draft {
  const refills = weighed(preview).map((refill): [string, string] => [
    `${refill.empty_grams}`,
    refill.reusable_spools[0]?.name ?? "",
  ]);
  const places = preview.places.locations
    .filter((location) => location.kind === "new")
    .map((location): [string, PlaceChoice] => [location.text, { create: true }]);
  return {
    currency: preview.file.prices.currency ?? "USD",
    usedUp: true,
    filaments: keyed([]),
    differences: keyed([]),
    refills: keyed(refills),
    places: keyed(places),
    onPrinter: preview.places.printer_destination?.id ?? "",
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
    ...(onPrinter ? { on_printer: draft.onPrinter ? { place_id: draft.onPrinter } : { not_placed: true } } : {}),
    ...(draft.skip.length > 0 ? { skip: draft.skip } : {}),
  };
}

function filamentChoices(chosen: Record<string, string>) {
  return Object.fromEntries(
    Object.entries(chosen).map(([key, choice]) => [key, choice === "custom" ? { custom: true } : { color_id: choice }]),
  );
}

function chosenValues(preview: Preview, chosen: Draft["differences"]) {
  return Object.fromEntries(
    preview.differences
      .filter((difference) => chosen[difference.filament])
      .map((difference) => {
        const fields = chosen[difference.filament];
        const values = difference.values
          .filter((value) => fields[value.field] !== undefined)
          .map((value) => [value.field, value.choices[fields[value.field]].value]);
        return [difference.filament, Object.fromEntries(values)];
      }),
  );
}

function refillChoices(preview: Preview, names: Record<string, string>) {
  return weighed(preview).flatMap((refill) => {
    const name = (names[refill.empty_grams] ?? "").trim();
    if (!name) return [];
    const yours = refill.reusable_spools.find((type) => type.name === name);
    const holder = yours ? { reusable_spool_id: yours.id } : { name };
    return [{ empty_grams: refill.empty_grams, ...holder }];
  });
}

/**
 * Spools the import adds: the file's, less those already here, likely duplicates unticked and,
 * when left out, the used-up ones, each spool left out once.
 */
export function importing(preview: Preview, draft: Pick<Draft, "usedUp" | "skip">): number {
  const here = preview.already_here.map((spool) => spool.source_id);
  const usedUp = draft.usedUp ? [] : preview.file.used_up_ids;
  return preview.file.spools - new Set([...here, ...draft.skip, ...usedUp]).size;
}

/** "Bambu Lab PLA Metal · Iron Gray Metallic". */
export function filamentName(filament: ImportFilament): string {
  const product = [filament.brand, filament.product ?? filament.material].filter(Boolean).join(" ");
  return [product, filament.color_name].filter(Boolean).join(" · ");
}

/** "Bambu Lab PLA Basic · Jade White", a catalog color as a choice reads. */
export const colorName = (color: ColorChoice) =>
  [`${color.brand} ${color.filament}`, color.color].filter(Boolean).join(" · ");

export const previewImport = (source: ImportSource, file: string) =>
  send<Preview>("POST", "/api/filament/import/preview", { source, file });

export const importSpools = (body: ReturnType<typeof importBody>) => send<Added>("POST", "/api/filament/import", body);

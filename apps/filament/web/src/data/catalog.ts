// The filament catalog as the filament service answers it (/api/filament/catalog). Nothing
// here renders.

import type { RequestContext } from "@prism3d/shared/runtime";
import type { Erratum, Measurement } from "./errata";
import type { FilamentType } from "./filament-type";
import { answer } from "./request";

export type { Erratum, Made, Measurement } from "./errata";

export type Family = "red" | "orange" | "yellow" | "green" | "blue" | "purple" | "black" | "white" | "gray";

/** The lowest and highest of a setting; either end can be missing from the catalogs. */
export type Range = { min: number | null; max: number | null } | null;
/** °C. */
export type Temperatures = Range;
export type Drying = { temperature: number | null; hours: number | null } | null;

/** A catalog the merged catalog takes values from (ADR 0016). "maker" is the maker's own data sheet. */
export type Source = "maker" | "ofdb" | "openprinttag";

/** Which catalog each value came from, by the value's field name. */
export type Sources = Partial<Record<string, Source>>;

export type Facet = { id: string; name: string; count: number };

export type Overview = {
  version: string | null;
  attribution: string | null;
  filament_count: number;
  brand_count: number;
  materials: Facet[];
  brands: Facet[];
  colors: Family[];
};

export type Card = {
  id: string;
  brand: string;
  name: string;
  material: string;
  diameters: number[];
  color_count: number;
  swatches: (string | null)[];
  nozzle: Temperatures;
  bed: Temperatures;
  drying: Drying;
  discontinued: boolean;
  owned: number;
};

export type Page = { attribution: string | null; total: number; offset: number; filaments: Card[] };

export type StoreLink = { store: string; url: string };

/** The empty spool's size, millimeters. */
export type Spool = { outer_diameter: number; width: number; hole_diameter: number };

export type Size = {
  weight: number;
  diameter: number;
  refill: boolean;
  empty_spool_weight: number | null;
  /** The GTIN on the packaging. */
  barcode: string | null;
  /** The maker's own number for this size. */
  sku: string | null;
  spool: Spool | null;
  stores: StoreLink[];
  sources: Sources;
};

export type Color = {
  id: string;
  origin: Source;
  name: string;
  hex: string | null;
  hexes: string[];
  transmission_distance: number | null;
  /** CIE L*a*b*. */
  lab: [number, number, number] | null;
  ral: string | null;
  pantone: string | null;
  traits: string[];
  discontinued: boolean;
  sizes: Size[];
  sources: Sources;
};

export type SizeSummary = {
  weight: number;
  diameter: number;
  refill: boolean;
  empty_spool_weight: number | null;
  spool: Spool | null;
  stores: string[];
  sources: Sources;
};

export type Filament = {
  id: string;
  origin: Source;
  brand: { id: string; name: string };
  name: string;
  material: string;
  /** The type the catalog places it in, with its defaults; `null` when it gives none. */
  type: FilamentType | null;
  diameters: number[];
  /** Millimeters, plus or minus. */
  diameter_tolerance: number | null;
  density: number | null;
  nozzle: Temperatures;
  bed: Temperatures;
  chamber: Temperatures;
  drying: Drying;
  /** Part-cooling fan, percent. */
  fan: Range;
  /** mm³/s. */
  max_flow: number | null;
  /** mm/s. */
  print_speed: Range;
  enclosure: "required" | "recommended" | "not_needed" | null;
  /** The smallest nozzle, millimeters. */
  min_nozzle: number | null;
  shore_hardness: { scale: "A" | "D"; value: number } | null;
  /** What the maker's sheet says it is made of, when it says: a support for ABS is made of HIPS. */
  made_of: string | null;
  data_sheet_url: string | null;
  safety_sheet_url: string | null;
  datasheet: Measurement[];
  /** Values the catalog held back from the maker's sheets, in its order. */
  errata: Erratum[];
  discontinued: boolean;
  sources: Sources;
  colors: Color[];
  sizes: SizeSummary[];
};

/** A filament, and how many spools you own of each of its colors. */
export type FilamentPage = {
  attribution: string | null;
  filament: Filament;
  owned: Record<string, number>;
  /** Names resolved for the requested locale, keyed by canonical color ID. */
  localized_names?: Readonly<Record<string, string>>;
  /** Display-only HEX fallbacks keyed by canonical color ID. */
  approximate_swatches?: Readonly<Record<string, string>>;
};

/** A color, its filament, and how many spools of it you own. */
export type ColorPage = {
  attribution: string | null;
  filament: Filament;
  color: Color;
  owned: number;
  /** The name resolved for the requested locale, if any. */
  localized_name?: string;
  /** Display-only HEX fallback; never a substitute for the color's data. */
  approximate_swatch?: string;
};

/** The catalog's search and filters, as they are kept in the page's address. */
export type Filters = {
  q: string;
  material: string | null;
  brand: string | null;
  color: Family | null;
  trait: string | null;
};

/** Cards on a page; the service gives this many unless asked for another number. */
export const PAGE_SIZE = 48;

const families: Family[] = ["red", "orange", "yellow", "green", "blue", "purple", "black", "white", "gray"];

export function filtersFrom(search: string): Filters {
  const params = new URLSearchParams(search);
  const color = params.get("color");
  return {
    q: params.get("q") ?? "",
    material: params.get("material"),
    brand: params.get("brand"),
    color: families.find((family) => family === color) ?? null,
    trait: params.get("trait"),
  };
}

/** The query string for `filters`, without the defaults, so a plain catalog has none. A search of
 * only spaces is no search. */
export function searchOf(filters: Filters, offset = 0): string {
  const params = new URLSearchParams();
  // Kept as typed, so a space between words survives while the next word is typed.
  if (filters.q.trim()) params.set("q", filters.q);
  if (filters.material) params.set("material", filters.material);
  if (filters.brand) params.set("brand", filters.brand);
  if (filters.color) params.set("color", filters.color);
  if (filters.trait) params.set("trait", filters.trait);
  if (offset > 0) params.set("offset", String(offset));
  const text = params.toString();
  return text ? `?${text}` : "";
}

export async function read<T>(path: string, context: RequestContext): Promise<T> {
  const response = await answer(path, { headers: { Accept: "application/json" } }, context);
  if (!response.ok) throw new Error(`${path} answered ${response.status}`);
  return (await response.json()) as T;
}

export const getOverview = (context: RequestContext) => read<Overview>("/api/filament/catalog", context);

/** Locale belongs to catalog reads, not the shareable filter URL or canonical callers. */
function localizedSearch(search: string, locale?: string): string {
  if (!locale) return search;
  const params = new URLSearchParams(search);
  params.set("locale", locale);
  return `?${params}`;
}

export const searchFilaments = (filters: Filters, offset: number, context: RequestContext, locale?: string) =>
  read<Page>(`/api/filament/catalog/filaments${localizedSearch(searchOf(filters, offset), locale)}`, context);

/** `null` when the service answers 404. */
async function readOrMissing<T>(path: string, context: RequestContext): Promise<T | null> {
  const response = await answer(path, { headers: { Accept: "application/json" } }, context);
  if (response.status === 404) return null;
  if (!response.ok) throw new Error(`${path} answered ${response.status}`);
  return (await response.json()) as T;
}

/** `null` when the catalog has no filament with that id. */
export const getFilament = (id: string, context: RequestContext, locale?: string) =>
  readOrMissing<FilamentPage>(
    `/api/filament/catalog/filaments/${encodeURIComponent(id)}${localizedSearch("", locale)}`,
    context,
  );

/** `null` when the catalog has no color with that id. */
export const getColor = (id: string, context: RequestContext, locale: string) =>
  readOrMissing<ColorPage>(
    `/api/filament/catalog/colors/${encodeURIComponent(id)}${localizedSearch("", locale)}`,
    context,
  );

/** A filament's page in the app. */
export const filamentHref = (id: string) => `/filament/catalog/${encodeURIComponent(id)}`;

/** A color's page in the app. */
export const colorHref = (id: string) => `/filament/catalog/colors/${encodeURIComponent(id)}`;

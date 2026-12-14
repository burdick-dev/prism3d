// The filament catalog as the filament service answers it (/api/filament/catalog). Nothing
// here renders.

import { loginPath } from "../../sign-in/flow";
import type { FilamentType } from "./filament-type";

export type Family = "red" | "orange" | "yellow" | "green" | "blue" | "purple" | "black" | "white" | "gray";

/** The lowest and highest of a setting; either end can be missing from the catalogs. */
export type Range = { min: number | null; max: number | null } | null;
/** °C. */
export type Temperatures = Range;
export type Drying = { temperature: number | null; hours: number | null } | null;

/** A catalog the merged catalog takes values from (ADR 0016). "maker" is the maker's own data sheet. */
export type Source = "maker" | "ofdb" | "openprinttag" | "filamentcolors";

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
  swatches: string[];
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

/** A printed swatch of the color, measured and photographed at FilamentColors.xyz. */
export type Measured = {
  hex: string | null;
  transmission_distance: number | null;
  front_photo: string | null;
  back_photo: string | null;
  /** The swatch's page. */
  url: string;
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
  measured: Measured | null;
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

/** One result from the maker's data sheet, such as tensile strength along X-Y. */
export type Measurement = {
  property: string;
  /** "XY", "Z", or null when the sheet does not say. */
  direction: string | null;
  value: number;
  plus_minus: number | null;
  unit: string;
  standard: string | null;
  /** The catalog this result came from; one filament's results can come from more than one. */
  source: Source;
};

/** A value a maker's sheet or store page states that the catalog held back (#222). */
export type Erratum = {
  /** The catalog that read the value. */
  source: Source;
  /** The sheet or page that states it. */
  url: string;
  /** Such as "tensile_modulus", or a print setting such as "bed"; null for a statement the
   * catalog could not place. */
  property: string | null;
  direction: string | null;
  value: number | null;
  plus_minus: number | null;
  unit: string | null;
  /** The sheet's own words, when the catalog kept them. */
  quote: string | null;
  /** Why it was held back, in the catalog's words. */
  reason: string;
  kind: "failed_check" | "doubted" | "excluded_by_rule";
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
export type FilamentPage = { attribution: string | null; filament: Filament; owned: Record<string, number> };

/** A color, its filament, and how many spools of it you own. */
export type ColorPage = { attribution: string | null; filament: Filament; color: Color; owned: number };

/** The catalog's search and filters, as they are kept in the page's address. */
export type Filters = {
  q: string;
  material: string | null;
  brand: string | null;
  color: Family | null;
  trait: string | null;
  owned: boolean;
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
    owned: params.get("owned") === "true",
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
  if (filters.owned) params.set("owned", "true");
  if (offset > 0) params.set("offset", String(offset));
  const text = params.toString();
  return text ? `?${text}` : "";
}

/** Thrown once the session has ended; the page is already on its way to sign-in. */
export class SignedOut extends Error {}

export async function answer(path: string): Promise<Response> {
  const response = await fetch(path);
  if (response.status === 401) {
    window.location.assign(loginPath(window.location.pathname + window.location.search));
    throw new SignedOut(path);
  }
  return response;
}

export async function read<T>(path: string): Promise<T> {
  const response = await answer(path);
  if (!response.ok) throw new Error(`${path} answered ${response.status}`);
  return (await response.json()) as T;
}

export const getOverview = () => read<Overview>("/api/filament/catalog");

export const searchFilaments = (filters: Filters, offset: number) =>
  read<Page>(`/api/filament/catalog/filaments${searchOf(filters, offset)}`);

/** `null` when the service answers 404. */
async function readOrMissing<T>(path: string): Promise<T | null> {
  const response = await answer(path);
  if (response.status === 404) return null;
  if (!response.ok) throw new Error(`${path} answered ${response.status}`);
  return (await response.json()) as T;
}

/** `null` when the catalog has no filament with that id. */
export const getFilament = (id: string) =>
  readOrMissing<FilamentPage>(`/api/filament/catalog/filaments/${encodeURIComponent(id)}`);

/** `null` when the catalog has no color with that id. */
export const getColor = (id: string) =>
  readOrMissing<ColorPage>(`/api/filament/catalog/colors/${encodeURIComponent(id)}`);

/** A filament's page in the app. */
export const filamentHref = (id: string) => `/filament/catalog/${encodeURIComponent(id)}`;

/** A color's page in the app. */
export const colorHref = (id: string) => `/filament/catalog/colors/${encodeURIComponent(id)}`;

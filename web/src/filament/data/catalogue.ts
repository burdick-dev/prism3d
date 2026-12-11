// The filament catalogue as the filament service answers it (/api/filament/catalogue). Nothing
// here renders.

import { loginPath } from "../../sign-in/flow";

export type Family = "red" | "orange" | "yellow" | "green" | "blue" | "purple" | "black" | "white" | "grey";

/** °C. Either end can be missing from the dataset. */
export type Temperatures = { min: number | null; max: number | null } | null;
export type Drying = { temperature: number | null; hours: number | null } | null;

export type Facet = { id: string; name: string; count: number };

export type Overview = {
  version: string | null;
  attribution: string | null;
  filament_count: number;
  brand_count: number;
  materials: Facet[];
  brands: Facet[];
  colours: Family[];
};

export type Card = {
  id: string;
  brand: string;
  name: string;
  material: string;
  diameters: number[];
  colour_count: number;
  swatches: string[];
  nozzle: Temperatures;
  bed: Temperatures;
  drying: Drying;
  discontinued: boolean;
  owned: number;
};

export type Page = { attribution: string | null; total: number; offset: number; filaments: Card[] };

export type StoreLink = { store: string; url: string };

export type Size = {
  weight: number;
  diameter: number;
  refill: boolean;
  empty_spool_weight: number | null;
  barcode: string | null;
  stores: StoreLink[];
};

export type Colour = {
  id: string;
  name: string;
  hex: string | null;
  hexes: string[];
  transmission_distance: number | null;
  traits: string[];
  discontinued: boolean;
  sizes: Size[];
};

export type SizeSummary = {
  weight: number;
  diameter: number;
  refill: boolean;
  empty_spool_weight: number | null;
  stores: string[];
};

export type Filament = {
  id: string;
  brand: { id: string; name: string };
  name: string;
  material: string;
  diameters: number[];
  density: number | null;
  nozzle: Temperatures;
  bed: Temperatures;
  drying: Drying;
  data_sheet_url: string | null;
  discontinued: boolean;
  colours: Colour[];
  sizes: SizeSummary[];
};

/** A filament, and how many spools you own of each of its colours. */
export type FilamentPage = { attribution: string | null; filament: Filament; owned: Record<string, number> };

/** The catalogue's search and filters, as they are kept in the page's address. */
export type Filters = {
  q: string;
  material: string | null;
  brand: string | null;
  colour: Family | null;
  trait: string | null;
  owned: boolean;
};

/** Cards on a page; the service gives this many unless asked for another number. */
export const PAGE_SIZE = 48;

const families: Family[] = ["red", "orange", "yellow", "green", "blue", "purple", "black", "white", "grey"];

export function filtersFrom(search: string): Filters {
  const params = new URLSearchParams(search);
  const colour = params.get("colour");
  return {
    q: params.get("q") ?? "",
    material: params.get("material"),
    brand: params.get("brand"),
    colour: families.find((family) => family === colour) ?? null,
    trait: params.get("trait"),
    owned: params.get("owned") === "true",
  };
}

/** The query string for `filters`, without the defaults, so a plain catalogue has none. A search of
 * only spaces is no search. */
export function searchOf(filters: Filters, offset = 0): string {
  const params = new URLSearchParams();
  // Kept as typed, so a space between words survives while the next word is typed.
  if (filters.q.trim()) params.set("q", filters.q);
  if (filters.material) params.set("material", filters.material);
  if (filters.brand) params.set("brand", filters.brand);
  if (filters.colour) params.set("colour", filters.colour);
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

export const getOverview = () => read<Overview>("/api/filament/catalogue");

export const searchFilaments = (filters: Filters, offset: number) =>
  read<Page>(`/api/filament/catalogue/filaments${searchOf(filters, offset)}`);

/** `null` when the catalogue has no filament with that id. */
export async function getFilament(id: string): Promise<FilamentPage | null> {
  const path = `/api/filament/catalogue/filaments/${encodeURIComponent(id)}`;
  const response = await answer(path);
  if (response.status === 404) return null;
  if (!response.ok) throw new Error(`${path} answered ${response.status}`);
  return (await response.json()) as FilamentPage;
}

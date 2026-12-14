// What a maker's data sheet states for a filament: the results the catalog took, and the values it
// held back. Nothing here renders.

import type { Source } from "./catalog";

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

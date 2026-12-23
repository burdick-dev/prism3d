// Shelves and cabinets as columns and rows, and a spool's spot on them (ADR 0019). How a place's
// size reads, which spools sit in each spot, and when Places draws a place's grid. Nothing here
// renders.

import { counted } from "./format";
import { slotName } from "./rfid-tags";

/** How many columns stand side by side, and how many rows each has. */
export type Grid = { columns: number; rows: number };

/** Anything with a place's columns and rows, which only a shelf or cabinet has. */
type Sized = { columns: number | null; rows: number | null };

/** Anything that may sit at a spot: its column and row, or none when no one has said yet. */
type Spotted = { column: number | null; row: number | null };

/** A 1 × 1 shelf or cabinet is plain storage, including shelves created by file import. */
export function gridOf({ columns, rows }: Sized): Grid | null {
  if (columns === null || rows === null || (columns === 1 && rows === 1)) return null;
  return { columns, rows };
}

/** "3 columns × 2 rows", or "3 rows" with one column. */
function sizeText(grid: Grid): string {
  const rows = counted(grid.rows, "row", "rows");
  return grid.columns > 1 ? `${counted(grid.columns, "column", "columns")} × ${rows}` : rows;
}

/**
 * What kind of place it is and how big, as a subtitle starts: "Shelf · 3 columns × 2 rows",
 * "Cabinet · 2 rows · has a dehumidifier", "Dryer". A printer's place says nothing here.
 */
export function kindParts(place: Sized & { kind: string; dehumidifier: boolean }): string[] {
  const kinds: Record<string, string> = { shelf: "Shelf", cabinet: "Cabinet", dryer: "Dryer" };
  const kind = kinds[place.kind];
  if (!kind) return [];
  const grid = gridOf(place);
  return [kind, ...(grid ? [sizeText(grid)] : []), ...(place.dehumidifier ? ["has a dehumidifier"] : [])];
}

/** "Col 3 · Row 1", or "Row 2" in a place with one column. */
export const spotLabel = (grid: Grid, column: number, row: number) =>
  grid.columns > 1 ? `Col ${column} · Row ${row}` : `Row ${row}`;

/** "Column 3, row 1", or "Row 2" in a place with one column, as a sentence says it. */
export const spotWords = (grid: Grid, column: number, row: number) =>
  grid.columns > 1 ? `Column ${column}, row ${row}` : `Row ${row}`;

/** A destination or current location, including only the spot a person needs to find it. */
export function placeText(target: Sized & { name: string }, spot: Spotted & { position: number | null }): string {
  const grid = gridOf(target);
  if (grid && spot.row !== null) return `${target.name} · ${spotWords(grid, spot.column ?? 1, spot.row)}`;
  return slotName(target.name, spot.position);
}

export type Cell<T> = { column: number; row: number; spools: T[] };

/** The place's spots, row 1 first and each row by column, with the spools in each. */
export function cells<T extends Spotted>(grid: Grid, spools: T[]): Cell<T>[][] {
  return Array.from({ length: grid.rows }, (_, r) =>
    Array.from({ length: grid.columns }, (_, c) => ({
      column: c + 1,
      row: r + 1,
      spools: spools.filter((spool) => spool.column === c + 1 && spool.row === r + 1),
    })),
  );
}

/** The spools in the place that have no column and row yet. */
export const noSpot = <T extends Spotted>(spools: T[]) => spools.filter((spool) => spool.row === null);

/** Above this many spools a card shows them by material instead of one by one. */
export const CROWDED = 12;

/** The most columns Places draws side by side: three on a laptop, two on a phone. */
export const widest = (narrow: boolean) => (narrow ? 2 : 3);

/** Whether Places shows a place by material instead of drawing it: too many spools, or more columns than fit. */
export function condensed(grid: Grid | null, spools: number, narrow: boolean): boolean {
  return spools > CROWDED || (grid !== null && grid.columns > widest(narrow));
}

/** A spot as an address keeps it: "3-1", or "none" for the spools with no spot yet. */
export type SpotKey = string;

export const spotKey = (column: number, row: number): SpotKey => `${column}-${row}`;

/** Whether a spool sits at the spot `key` names. */
export function atSpot(spool: Spotted, key: SpotKey): boolean {
  if (key === "none") return spool.row === null;
  return spool.row !== null && spotKey(spool.column ?? 1, spool.row) === key;
}

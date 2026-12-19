// The place, spot and AMS position Receive puts the spools in. Nothing here renders.

import { useState } from "react";
import type { PlaceCard, SpotChoice } from "../data/places";
import { type Grid, gridOf, spotWords } from "../data/spots";

export type Spot = { place: string | null; column: number | null; row: number | null; position: number | null };

const NONE: Spot = { place: null, column: null, row: null, position: null };

export function useSpot() {
  const [spot, setSpot] = useState<Spot>(NONE);
  return {
    spot,
    choose: (place: string) => setSpot({ ...NONE, place }),
    setColumn: (column: number | null) => setSpot((now) => ({ ...now, column })),
    setRow: (row: number | null) => setSpot((now) => ({ ...now, row })),
    setPosition: (position: number | null) => setSpot((now) => ({ ...now, position })),
  };
}

/** The grid of a shelf or cabinet, or null for a place without spots. */
export const gridAt = (target: PlaceCard | null): Grid | null => (target ? gridOf(target) : null);

/**
 * Whether the spot is whole: in a place with columns, a column and a row or neither, so a column
 * chosen without its row is never dropped.
 */
export function spotReady(target: PlaceCard, spot: Spot): boolean {
  const grid = gridAt(target);
  if (!grid || grid.columns === 1) return true;
  return (spot.column === null) === (spot.row === null);
}

const positionOf = (spot: Spot): SpotChoice | null => (spot.position === null ? null : { position: spot.position });

/** What Receive sends for the spot: a row and column, unless the place has one; or an AMS position. */
export function spotChoiceOf(target: PlaceCard, spot: Spot): SpotChoice | null {
  if (target.kind === "ams") return positionOf(spot);
  if (!gridAt(target) || spot.row === null) return null;
  // A place with one column offers no column to choose, so the service takes column 1.
  return { column: spot.column ?? undefined, row: spot.row };
}

/** "Shelf A · Column 2, row 1", "AMS 1 · Position 3", or the place's name alone. */
export function placeText(target: PlaceCard, spot: Spot): string {
  const grid = gridAt(target);
  if (grid && spot.row !== null) return `${target.name} · ${spotWords(grid, spot.column ?? 1, spot.row)}`;
  if (spot.position !== null) return `${target.name} · Position ${spot.position}`;
  return target.name;
}

// The place, spot and AMS position Receive puts the spools in. Nothing here renders.

import { useState } from "react";
import type { Destination } from "../data/on-order";
import type { PlaceCard } from "../data/places";
import type { SpotChoice } from "../data/spool-changes";
import { HOLDING } from "../data/spools";
import { type Grid, gridOf, placeText } from "../data/spots";

type Spot = { place: string | null; column: number | null; row: number | null; position: number | null };

const NONE: Spot = { place: null, column: null, row: null, position: null };

export function useSpot(places: PlaceCard[] = []) {
  const [spot, setSpot] = useState<Spot>(NONE);
  const target = places.find((place) => place.code === spot.place) ?? null;
  return {
    spot,
    places,
    target,
    destination: destinationOf(target, spot),
    choose: (place: string | null) => setSpot({ ...NONE, place }),
    setColumn: (column: number | null) => setSpot((now) => ({ ...now, column })),
    setRow: (row: number | null) => setSpot((now) => ({ ...now, row })),
    setPosition: (position: number | null) => setSpot((now) => ({ ...now, position })),
  };
}

export type Chosen = { to: Destination; label: string };

/** A missing physical place or unfinished spot needs another choice, never a silent move to Holding. */
function destinationOf(target: PlaceCard | null, spot: Spot): Chosen | null {
  if (spot.place === null) return { to: { place: null }, label: HOLDING };
  if (!target || !spotReady(target, spot)) return null;
  return { to: { place: target.code, ...spotChoiceOf(target, spot) }, label: placeText(target, spot) };
}

/** The grid of a shelf or cabinet, or null for a place without spots. */
export const gridAt = (target: PlaceCard | null): Grid | null => (target ? gridOf(target) : null);

/**
 * Whether the spot is whole: in a place with columns, a column and a row or neither, so a column
 * chosen without its row is never dropped.
 */
function spotReady(target: PlaceCard, spot: Spot): boolean {
  const grid = gridAt(target);
  if (!grid || grid.columns === 1) return true;
  return (spot.column === null) === (spot.row === null);
}

const positionOf = (spot: Spot): SpotChoice | null => (spot.position === null ? null : { position: spot.position });

/** What Receive sends for the spot: a row and column, unless the place has one; or an AMS position. */
function spotChoiceOf(target: PlaceCard, spot: Spot): SpotChoice | null {
  if (target.kind === "ams") return positionOf(spot);
  if (!gridAt(target) || spot.row === null) return null;
  // A place with one column offers no column to choose, so the service takes column 1.
  return { column: spot.column ?? undefined, row: spot.row };
}

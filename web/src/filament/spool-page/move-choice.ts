// The place, spot and AMS position chosen in Move, starting where the spool is now. Nothing here
// renders.

import { useState } from "react";
import type { Spool } from "../data/spools";
import { type Grid, spotWords } from "../data/spots";

type Spot = { column: number | null; row: number | null; position: number | null };

const NO_SPOT: Spot = { column: null, row: null, position: null };

/** The spot a move to place `id` starts at: where the spool is now, or its home's spot. */
function startingSpot(spool: Spool, id: string | null): Spot {
  const place = spool.place;
  if (id !== null && id === place?.code) return { column: place.column, row: place.row, position: place.position };
  const home = spool.home;
  if (id !== null && id === home?.code) return { column: home.column, row: home.row, position: null };
  return NO_SPOT;
}

/** "Column 3, row 1 is its home.", or "Its home is {path}." when the home has no spot. */
export function homeNote(spool: Spool, grid: Grid, place: string): string | null {
  const home = spool.home;
  if (!home || home.code !== place) return null;
  if (home.row === null) return `Its home is ${home.path}.`;
  return `${spotWords(grid, home.column ?? 1, home.row)} is its home.`;
}

export function useChoice(spool: Spool) {
  const start = spool.place?.code ?? null;
  const [chosen, setChosen] = useState<string | null>(start);
  const [spot, setSpot] = useState<Spot>(startingSpot(spool, start));
  const choose = (id: string | null) => {
    setChosen(id);
    setSpot(startingSpot(spool, id));
  };
  const now = startingSpot(spool, start);
  const unchanged =
    chosen === start && spot.column === now.column && spot.row === now.row && spot.position === now.position;
  return {
    chosen,
    ...spot,
    choose,
    setColumn: (column: number | null) => setSpot((s) => ({ ...s, column })),
    setRow: (row: number | null) => setSpot((s) => ({ ...s, row })),
    setPosition: (position: number | null) => setSpot((s) => ({ ...s, position })),
    unchanged,
  };
}

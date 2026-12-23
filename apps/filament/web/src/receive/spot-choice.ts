import type { Destination } from "../data/on-order";
import type { PlaceCard } from "../data/places";
import { inPrinter } from "../data/printer-places";
import type { SpotChoice } from "../data/spool-changes";
import { HOLDING } from "../data/spools";
import { gridOf, placeText } from "../data/spots";

export type Spot = {
  place: string | null;
  column: number | null;
  row: number | null;
  position: number | null;
};

export const startingSpot = (place: string | null = null): Spot => ({
  place,
  column: null,
  row: null,
  position: null,
});

export type Chosen = { to: Destination; label: string };

/** Only one spool can take an external holder. Without Printers, hide its places. */
export function receiptPlaces(places: readonly PlaceCard[], single: boolean, printers: boolean): PlaceCard[] {
  return places.filter((place) => (printers || !inPrinter(place)) && (single || place.kind !== "external"));
}

/** A vanished place or an unfinished spot is never silently changed to Holding. */
export function destinationOf(places: readonly PlaceCard[], spot: Spot): Chosen | null {
  if (spot.place === null) return { to: { place: null }, label: HOLDING };
  const target = places.find((place) => place.code === spot.place);
  if (!target || !spotReady(target, spot)) return null;
  return { to: { place: target.code, ...spotChoiceOf(target, spot) }, label: placeText(target, spot) };
}

/** In a place with columns, choose both column and row or leave the spot unassigned. */
function spotReady(target: PlaceCard, spot: Spot): boolean {
  const grid = gridOf(target);
  return !grid || grid.columns === 1 || (spot.column === null) === (spot.row === null);
}

function spotChoiceOf(target: PlaceCard, spot: Spot): SpotChoice | null {
  if (target.kind === "ams") return spot.position === null ? null : { position: spot.position };
  if (!gridOf(target) || spot.row === null) return null;
  // A place with one column offers no column to choose; the service supplies column 1.
  return { column: spot.column ?? undefined, row: spot.row };
}

import { changed, placeSpool, reviewsPlacement, type Target } from "../data/assignment";
import { unreadReview } from "../data/placement-review";
import type { PlaceCard } from "../data/places";
import { moveSpool, type SpotChoice } from "../data/spool-changes";
import type { Spool } from "../data/spools";
import { gridOf } from "../data/spots";

export type Destination = {
  place: string | null;
  column: number | null;
  row: number | null;
  position: number | null;
  reviewed?: Target;
};

export function startingSpot(spool: Spool, place: string | null): Destination {
  const current = spool.place;
  const home = spool.home;
  if (place !== null && place === current?.code) {
    return { place, column: current.column, row: current.row, position: current.position };
  }
  if (place !== null && place === home?.code) return { place, column: home.column, row: home.row, position: null };
  return { place, column: null, row: null, position: null };
}

/** Record the selected slot from the rendered list, not from the next answer to arrive. */
export function reviewDestination(choice: Destination, place: PlaceCard | undefined): Destination {
  const { reviewed: _, ...selection } = choice;
  if (!place) return selection;
  const reviewed = { place, position: selection.position };
  return reviewsPlacement(reviewed) ? { ...selection, reviewed } : selection;
}

function storageSpot(place: PlaceCard, choice: Destination): SpotChoice | null {
  const grid = gridOf(place);
  if (!grid) return null;
  return { column: grid.columns > 1 ? (choice.column ?? undefined) : undefined, row: choice.row ?? undefined };
}

export async function moveDestination(code: string, choice: Destination, places: PlaceCard[]) {
  if (choice.place === null) return moveSpool(code, null);
  const place = places.find((place) => place.code === choice.place);
  if (!place) return unreadReview;
  if (choice.reviewed) {
    return changed(choice.reviewed, places) ? unreadReview : placeSpool(choice.reviewed, code);
  }
  // A new machine slot cannot inherit an ordinary destination's confirmation.
  if (reviewsPlacement({ place, position: choice.position })) return unreadReview;
  return moveSpool(code, place.code, storageSpot(place, choice));
}

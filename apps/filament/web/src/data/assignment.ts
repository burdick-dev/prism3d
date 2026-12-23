import { searched } from "../../../../../shared/web/src/spool-search";
import { materialName } from "../material";
import { placementReviewAt, unreadReview } from "./placement-review";
import type { Chip, PlaceCard, Places } from "./places";
import { readingAt } from "./printer-places";
import { linkRfidTag, slotName } from "./rfid-tags";
import { type Expected, moveSpool } from "./spool-changes";
import { HOLDING } from "./spools";
import { placeText } from "./spots";

export type Target = { place: PlaceCard; position: number | null };

/** The destination and any existing occupant the person saw when opening the picker. */
export function destination({ place, position }: Target) {
  const report = place.reported.find((r) => r.position === position);
  const occupants = place.spools.filter((chip) => chip.position === position);
  return { name: slotName(place.name, position), report, occupants, reading: readingAt(place, position) };
}

/** Percentage changes during a print don't identify a different spool. */
function identity({ reading, report, occupants }: ReturnType<typeof destination>) {
  return JSON.stringify([
    reading?.seen_at,
    reading?.loaded,
    reading?.linked_code,
    report,
    occupants.map(({ id, code }) => [id, code]),
  ]);
}

/** Don't turn a newly arrived printer report into a replacement the person didn't confirm. */
export function changed(target: Target, places: PlaceCard[]): boolean {
  const place = places.find((p) => p.code === target.place.code);
  if (!place) return true;
  if (place.kind !== target.place.kind) return true;
  if (place.kind === "dryer") return false;
  const now = destination({ place, position: target.position });
  const before = destination(target);
  return (
    identity(now) !== identity(before) ||
    place.printer?.id !== target.place.printer?.id ||
    place.attached !== target.place.attached ||
    place.positions !== target.place.positions
  );
}

export type Choice = { chip: Chip; from: string; fromPlace?: string };

function expectation(target: Target, fromPlace: string | undefined): Expected {
  const { occupants, reading } = destination(target);
  const expected: Expected = { place: target.place.code, occupants: occupants.map(({ code }) => code) };
  if (reading?.seen_at !== undefined) expected.seen_at = reading.seen_at;
  if (fromPlace !== undefined) expected.from_place = fromPlace;
  return expected;
}

/** A specific printer position displaces stock; a dryer or unpositioned AMS does not. */
export function reviewsPlacement({ place, position }: Target) {
  return place.kind === "external" || (place.kind === "ams" && position !== null);
}

/** Submit the reviewed destination, never an ordinary move in place of a missing review. */
export async function placeSpool(target: Target, code: string, fromPlace?: string, link = false) {
  const { place, position } = target;
  const spot = position === null ? null : { position };
  if (!reviewsPlacement(target)) return moveSpool(code, place.code, spot);
  const review = placementReviewAt(place.placement_reviews, position);
  if (!review) return unreadReview;
  const expected = expectation(target, fromPlace);
  const tag = link ? destination(target).report?.rfid_tag : undefined;
  return tag ? linkRfidTag(code, tag, review, expected) : moveSpool(code, place.code, spot, expected, review);
}

/** A linked tag identifies one spool. An unclaimed tag can only be linked to an untagged spool. */
function eligible(chip: Chip, { reading, report, occupants }: ReturnType<typeof destination>) {
  if (reading?.linked_code && chip.code !== reading.linked_code) return false;
  return report?.rfid_tag ? !chip.has_rfid : !occupants.some(({ code }) => code === chip.code);
}

/** Search all in-stock spools, including Holding. A report is a hint, never an automatic choice. */
export function choices(places: Places, target: Target | null, query: string): Choice[] {
  // Participation in an earlier drying session is independent of the spool's current location.
  const slot = target && destination(target);
  const found: Choice[] = [];
  const suggested: Choice[] = [];
  function include(chip: Chip, from: string) {
    if (slot && !eligible(chip, slot)) return;
    const filament = chip.filament;
    const fields = [filament?.brand, filament?.name, filament && materialName(filament.material), chip.color?.name];
    if (!searched(query, chip.code, from, ...fields)) return;
    const match = slot?.report && searched(slot.report.filament, ...fields);
    (match ? suggested : found).push({ chip, from });
  }
  for (const chip of places.not_placed) include(chip, HOLDING);
  for (const place of places.places) {
    for (const chip of place.spools) include(chip, placeText(place, chip));
  }
  return suggested.concat(found);
}

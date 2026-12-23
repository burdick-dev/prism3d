import { materialName } from "../../material";
import { placementReviewOf, unreadPlacementReview } from "../../placement-review";
import { searched } from "../../spool-search";
import type { Chip, PlaceCard, Places } from "./places";
import { readingAt } from "./printer-places";
import { keys, refresh } from "./query";
import { linkRfidTag, slotName } from "./rfid-tags";
import { type Changed, type Expected, moveSpool } from "./spool-changes";
import { HOLDING, type Spool } from "./spools";
import { placeText } from "./spots";

export type Target = { place: PlaceCard; position: number | null };

/** The destination and any existing occupant the person saw when opening the picker. */
export function destination({ place, position }: Target) {
  const report = place.reported.find((r) => r.position === position);
  const occupants = place.spools.filter((chip) => chip.position === position).map((chip) => chip.code);
  return { name: slotName(place.name, position), report, occupants, reading: readingAt(place, position) };
}

/** Percentage changes during a print don't identify a different spool. */
function identity({ reading, report }: ReturnType<typeof destination>) {
  return JSON.stringify([reading?.seen_at, reading?.linked_code, report]);
}

/** Don't turn a newly arrived printer report into a replacement the person didn't confirm. */
export function changed(target: Target, places: PlaceCard[]): boolean {
  const place = places.find((p) => p.code === target.place.code);
  if (!place) return true;
  if (place.kind === "dryer") return false;
  const now = destination({ place, position: target.position });
  const before = destination(target);
  return (
    identity(now) !== identity(before) ||
    place.printer?.id !== target.place.printer?.id ||
    now.occupants.join() !== before.occupants.join() ||
    place.attached !== target.place.attached ||
    place.positions !== target.place.positions
  );
}

export type Choice = { chip: Chip; from: string; fromPlace?: string };

/** What the person saw at the destination. A dryer never displaces its other spools. */
function expectation(target: Target, fromPlace: string | undefined): Expected | undefined {
  if (target.place.kind === "dryer") return undefined;
  const { occupants, reading } = destination(target);
  const expected: Expected = { place: target.place.code, occupants };
  if (reading?.seen_at !== undefined) expected.seen_at = reading.seen_at;
  if (fromPlace !== undefined) expected.from_place = fromPlace;
  return expected;
}

function placementReviewAt(reviews: unknown, position: number | null) {
  if (!Array.isArray(reviews)) return null;
  const entries: readonly unknown[] = reviews;
  for (const review of entries) {
    if (
      review &&
      typeof review === "object" &&
      "position" in review &&
      review.position === position &&
      "token" in review
    ) {
      return placementReviewOf(review.token);
    }
  }
  return null;
}

function submitAssignment(
  target: Target,
  { chip: { code }, fromPlace }: Choice,
  link: boolean,
): Promise<Changed<Spool>> {
  const { report } = destination(target);
  const { place, position } = target;
  const expected = expectation(target, fromPlace);
  const review = expected ? placementReviewAt(place.placement_reviews, position) : null;
  if (expected && !review) {
    return Promise.resolve({ ok: false, error: unreadPlacementReview, code: "stale_placement_review" });
  }
  const spot = position === null ? null : { position };
  return link && report?.rfid_tag
    ? linkRfidTag(code, report.rfid_tag, review, expected)
    : moveSpool(code, place.code, spot, expected, review);
}

/** Submit only the replacement that was confirmed and refresh the affected inventory. */
export async function assignSpool(target: Target, choice: Choice, link: boolean): Promise<Changed<Spool>> {
  const result = await submitAssignment(target, choice, link);
  if (result.ok) {
    for (const key of [keys.places, keys.shelf, ["place"], ["spool"]]) void refresh(key);
  } else if (result.code === "stale_placement_review") {
    // Update the next picker, not the snapshot already open for confirmation.
    void refresh(keys.places);
  }
  return result;
}

/** A linked tag identifies one spool. An unclaimed tag can only be linked to an untagged spool. */
function eligible(chip: Chip, { reading, report, occupants }: ReturnType<typeof destination>) {
  if (reading?.linked_code && chip.code !== reading.linked_code) return false;
  return report?.rfid_tag ? !chip.has_rfid : !occupants.includes(chip.code);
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

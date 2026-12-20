import { materialName } from "../../material";
import { searched } from "../../spool-search";
import { type Chip, moveSpool, type PlaceCard, type Places } from "./places";
import { keys, refresh } from "./query";
import { linkRfidTag, slotName } from "./rfid-tags";
import { HOLDING } from "./spools";
import { placeText } from "./spots";

export type Target = { place: PlaceCard; position: number | null };

/** The destination and any existing occupant the person saw when opening the picker. */
export function destination({ place, position }: Target) {
  const report = place.reported.find((r) => r.position === position);
  const occupants = place.spools.filter((chip) => chip.position === position).map((chip) => chip.code);
  return { name: slotName(place.name, position), report, occupants };
}

/** Don't turn a newly arrived printer report into a replacement the person didn't confirm. */
export function changed(target: Target, places: Places): boolean {
  const place = places.places.find((p) => p.code === target.place.code);
  if (!place) return true;
  if (place.kind === "dryer") return false;
  const now = destination({ place, position: target.position });
  const before = destination(target);
  return (
    JSON.stringify(now.report?.rfid_tag) !== JSON.stringify(before.report?.rfid_tag) ||
    place.printer?.id !== target.place.printer?.id ||
    now.report?.filament !== before.report?.filament ||
    now.occupants.join() !== before.occupants.join() ||
    place.attached !== target.place.attached ||
    place.positions !== target.place.positions
  );
}

export type Choice = { chip: Chip; from: string };

/** Submit only the replacement that was confirmed. A dryer never displaces its other spools. */
export async function assignSpool(target: Target, code: string, link: boolean) {
  const { report, occupants } = destination(target);
  const { place, position } = target;
  const expected = place.kind === "dryer" ? undefined : { place: place.code, occupants };
  const spot = position === null ? null : { position };
  const result =
    link && report?.rfid_tag
      ? await linkRfidTag(code, report.rfid_tag, expected)
      : await moveSpool(code, place.code, spot, expected);
  if (result.ok) {
    for (const key of [keys.places, keys.shelf, ["place"], ["spool"]]) void refresh(key);
  }
  return result;
}

/** Search all in-stock spools, including Holding. A report is a hint, never an automatic choice. */
export function choices(places: Places, target: Target, query: string): Choice[] {
  const { report, occupants } = destination(target);
  const found: Choice[] = [];
  const suggested: Choice[] = [];
  function include(chip: Chip, from: string) {
    if (report?.rfid_tag ? chip.has_rfid : occupants.includes(chip.code)) return;
    const filament = chip.filament;
    const fields = [filament?.brand, filament?.name, filament && materialName(filament.material), chip.color?.name];
    if (!searched(query, chip.code, from, ...fields)) return;
    const match = report && searched(report.filament, ...fields);
    (match ? suggested : found).push({ chip, from });
  }
  for (const chip of places.not_placed) include(chip, HOLDING);
  for (const place of places.places) {
    for (const chip of place.spools) include(chip, placeText(place, chip));
  }
  return suggested.concat(found);
}

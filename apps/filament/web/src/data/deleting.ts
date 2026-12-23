// Deleting a spool that has prints or drying recorded, by naming a replacement they move to
// (#123 step 6, ADR 0021). Nothing here renders.

import type { RequestContext } from "@prism3d/shared/runtime";
import { read } from "./catalog";
import { grams } from "./format";
import type { UsedUpSpool } from "./spool-changes";
import { listedText } from "./spool-names";
import type { Shelf } from "./spools";

/** What deleting a spool would move to a replacement. */
export type Moving = { prints: number; grams: number; drying_runs: number; tags: number };

export const getMoving = (code: string, context: RequestContext) =>
  read<Moving>(`/api/filament/spools/${code}/deleting`, context);

/** Whether the spool has prints or drying recorded, so deleting it needs a replacement. */
export const needsReplacement = (moving: Moving) => moving.prints > 0 || moving.drying_runs > 0;

const counted = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

/** The rows of What moves: "3 prints, 140 g", "1", "1 NFC or RFID tag"; a row with nothing is left out. */
export function movingRows(moving: Moving): [string, string][] {
  const rows: [string, string][] = [];
  if (moving.prints > 0) rows.push(["Prints", `${counted(moving.prints, "print", "prints")}, ${grams(moving.grams)}`]);
  if (moving.drying_runs > 0) rows.push(["Drying runs", String(moving.drying_runs)]);
  if (moving.tags > 0) rows.push(["Tags", counted(moving.tags, "tag", "tags")]);
  return rows;
}

/** A spool that can take another's prints. */
export type Replacement = { code: string; text: string; remaining: number };

/**
 * Every spool that can replace `code`: yours in stock, then used up, each "Aqua Blue · K7Q2M ·
 * 640 g left". A removed spool is in neither list.
 */
export function replacements(shelf: Shelf | null, usedUp: UsedUpSpool[] | null, code: string): Replacement[] {
  const inStock = (shelf?.groups ?? []).flatMap((group) => group.spools);
  const listed = [
    ...inStock.map((spool) => ({ spool, note: "" })),
    ...(usedUp ?? []).map((spool) => ({ spool, note: " · used up" })),
  ];
  return listed
    .filter(({ spool }) => spool.code !== code)
    .map(({ spool, note }) => ({
      code: spool.code,
      text: `${listedText(spool.color?.name, spool.code)} · ${grams(spool.remaining_grams)} left${note}`,
      remaining: spool.remaining_grams,
    }));
}

/** What the replacement would have left once the moved grams come off it, never below 0 g. */
export const leftAfter = (replacement: Replacement, moved: number) => Math.max(0, replacement.remaining - moved);

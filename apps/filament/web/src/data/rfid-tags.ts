// Linking a printer's RFID tag to a spool (#123 step 7, #12): the slots whose tag none of your
// spools has, your spools without an RFID tag, and the link. The filament service links a tag only
// while the printer reads it in that slot. Nothing here renders.

import type { RequestContext } from "@prism3d/shared/runtime";
import { read } from "./catalog";
import { placementReviewOf, unreadReview } from "./placement-review";
import { type Changed, type Expected, send } from "./spool-changes";
import type { Spool } from "./spools";

/**
 * An RFID tag a printer read on a spool, such as a Bambu Lab tray's, with the slot it reads it in:
 * a position of an AMS unit, or an external holder. It is linked only while the printer reads it there.
 */
export type RfidTag = {
  kind: string;
  value: string;
  printer: string;
  unit_id?: number;
  slot?: number;
  holder?: string;
};

/** A slot whose RFID tag none of your spools has, as Link an RFID tag lists it. */
export type UnlinkedSlot = {
  printer: string;
  unit_id: number | null;
  slot: number | null;
  holder: string | null;
  kind: string;
  value: string;
  /** The AMS or external holder: "h3c A". */
  place: string;
  placed?: string;
  /** Its position in that AMS; `null` on an external holder. */
  position: number | null;
  /** "Orange PLA Basic", as the printer describes it. */
  filament: string | null;
  brand: string | null;
  placement_review?: unknown;
};

/** One of your spools without an RFID tag, which a slot's tag could be linked to. */
export type UntaggedSpool = {
  code: string;
  color_id: string | null;
  /** "Orange PLA Basic"; `null` once its color has left the catalog. */
  name: string | null;
  /** Where it is: "Shelf A"; `null` when not placed. */
  place: string | null;
  remaining_grams: number;
};

export const getUnlinkedSlots = async (context: RequestContext) =>
  (await read<{ slots: UnlinkedSlot[] }>("/api/filament/rfid-tags/unlinked", context)).slots;

export const getUntaggedSpools = async (context: RequestContext) =>
  (await read<{ spools: UntaggedSpool[] }>("/api/filament/spools/untagged", context)).spools;

export async function linkRfidTag(
  code: string,
  tag: RfidTag,
  proof: unknown,
  expected?: Expected,
): Promise<Changed<Spool>> {
  const review = placementReviewOf(proof);
  if (review === null) return unreadReview;
  return send<Spool>("POST", `/api/filament/spools/${code}/rfid-tag`, { ...tag, expected }, undefined, review);
}

/** The tag a listed slot reads, with the slot it reads it in. */
export function tagOfSlot(slot: UnlinkedSlot): RfidTag {
  const where =
    slot.unit_id !== null && slot.slot !== null
      ? { unit_id: slot.unit_id, slot: slot.slot }
      : slot.holder !== null
        ? { holder: slot.holder }
        : {};
  return { kind: slot.kind, value: slot.value, printer: slot.printer, ...where };
}

/** The tag a printer card's Add this spool carries, with its slot, or `null` without one. */
export function tagOfParams(params: URLSearchParams): RfidTag | null {
  const [kind, value, printer] = [params.get("tag_kind"), params.get("tag"), params.get("printer")];
  if (!kind || !value || !printer) return null;
  const unit = params.get("unit_id");
  const slot = params.get("slot");
  if (!params.get("external") && unit !== null && slot !== null) {
    return { kind, value, printer, unit_id: Number(unit), slot: Number(slot) };
  }
  const holder = params.get("holder");
  return holder ? { kind, value, printer, holder } : { kind, value, printer };
}

/** "h3c A · Position 3", or the external holder's name. */
export const slotName = (place: string, position: number | null) =>
  position === null ? place : `${place} · Position ${position}`;

/** Your untagged spools of the slot's catalog color, or all of them, that color first. */
export function candidates(spools: UntaggedSpool[], colorId: string, all: boolean): UntaggedSpool[] {
  const matched = spools.filter((spool) => spool.color_id === colorId);
  return all ? [...matched, ...spools.filter((spool) => spool.color_id !== colorId)] : matched;
}

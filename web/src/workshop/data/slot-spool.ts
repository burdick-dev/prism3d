// Which of your spools a printer's slot holds, asked of the filament service by the slot's RFID
// tag, and the place the slot is: its AMS and position, or its external holder (#12, ADR 0019,
// Figma 222:1219). Also where Add a spool opens filled in from a slot no spool has.

import { skipToken, useQuery } from "@tanstack/react-query";
import { installed } from "../../lit-slice/document";
import { type PlacementReview, placementReviewOf } from "../../placement-review";
import { holderPoll } from "./holder-changes";
import type { Slot } from "./printers";
import { keys, refresh, workshopClient } from "./query";

/** A spool as the filament service names it for a slot. */
export type TaggedSpool = {
  code: string;
  color_name: string | null;
  /** The filament's material and the color's `#RRGGBB`, when the spool is a catalog color. */
  material?: string | null;
  hex?: string | null;
  remaining_weight_grams: number;
};

/** The place the filament service has for a slot: "H2D Workshop A" and its position. */
export type SlotPlace = {
  code: string;
  name: string;
  position: number | null;
  placementReview?: PlacementReview | null;
};

export type SlotSpool =
  | { state: "not-installed" }
  | { state: "reading" }
  | { state: "unread" }
  | { state: "none" }
  | { state: "found"; spool: TaggedSpool };

export type SlotAnswer = { spool: SlotSpool; place: SlotPlace | null };

/** Where a slot is, as the printer card knows it: its unit's name and the printer's id for that unit. */
export type SlotUnit = { name?: string; id?: number | undefined };

/** Where Add a spool opens in the filament app, filled in from this slot. */
export function addFromSlotHref(slot: Slot, printerId: string, unit: SlotUnit): string {
  const params = new URLSearchParams({ printer: printerId, slot: String(slot.index) });
  if (unit.name) params.set("unit", unit.name);
  if (unit.id != null) params.set("unit_id", String(unit.id));
  if (slot.external) params.set("external", "1");
  if (slot.holder) params.set("holder", slot.holder);
  if (slot.tag) {
    params.set("tag_kind", slot.tag.kind);
    params.set("tag", slot.tag.value);
  }
  const brand = slot.filament?.brand ?? (slot.tag?.kind === "bambu_rfid" ? "Bambu Lab" : null);
  if (brand) params.set("brand", brand);
  if (slot.filament?.name) params.set("product", slot.filament.name);
  if (slot.material) params.set("material", slot.material);
  if (slot.color) params.set("color", slot.color);
  if (slot.remaining != null) params.set("remaining", String(Math.round(slot.remaining)));
  return `/filament/spools/new?${params}`;
}

/** What the filament service is asked about a slot, or null when it has nothing to answer. */
function askedOf(slot: Slot, printerId: string, unit: SlotUnit): string | null {
  const inAms = !slot.external && unit.id != null;
  const onHolder = slot.external && Boolean(slot.holder);
  if (!slot.tag && !inAms && !onHolder) return null;
  const params = new URLSearchParams({ printer: printerId });
  if (slot.tag) {
    params.set("tag_kind", slot.tag.kind);
    params.set("tag", slot.tag.value);
  }
  if (inAms) {
    params.set("unit_id", String(unit.id));
    params.set("slot", String(slot.index));
  }
  if (onHolder && slot.holder) params.set("holder", slot.holder);
  return params.toString();
}

/** What the filament service says about a slot: its spool, by tag or as put in its place, and its place. */
async function readAnswer(asked: string, tagged: boolean, signal: AbortSignal): Promise<SlotAnswer> {
  const response = await fetch(`/api/filament/printer-slot?${asked}`, {
    credentials: "same-origin",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) throw new Error(String(response.status));
  const body = (await response.json()) as {
    spool: TaggedSpool | null;
    placed: TaggedSpool | null;
    place: SlotPlace | null;
    placement_review?: unknown;
  };
  const known = tagged ? body.spool : body.placed;
  const place = body.place ? { ...body.place, placementReview: placementReviewOf(body.placement_review) } : null;
  return { spool: known ? { state: "found", spool: known } : { state: "none" }, place };
}

/** Manual holders share one answer with their open details. Sensor slots read only on opening. */
export function useSlotSpool(slot: Slot, printerId: string, unit: SlotUnit = {}) {
  const asked = askedOf(slot, printerId, unit);
  const available = installed("filament");
  const key = slot.unreported ? [...keys.holders, asked] : ["sensor-slot", asked];
  const query = useQuery(
    {
      queryKey: key,
      queryFn: asked && available ? ({ signal }) => readAnswer(asked, Boolean(slot.tag), signal) : skipToken,
      // A card may have been collapsed while no stream was listening. Recheck on mount.
      staleTime: 0,
      refetchInterval: slot.unreported ? holderPoll : false,
    },
    workshopClient,
  );
  return { query, asked, available, reload: () => void refresh(key) };
}

/** A missing slot address needs no lookup; a failed lookup isn't an empty slot. */
export function slotAnswer({ query, asked, available }: ReturnType<typeof useSlotSpool>): SlotAnswer {
  if (!available) return { spool: { state: "not-installed" }, place: null };
  return query.data ?? { spool: { state: !asked ? "none" : query.isError ? "unread" : "reading" }, place: null };
}

// Which of your spools a printer's slot holds, asked of the filament service by the slot's RFID
// tag, and the place the slot is: its AMS and position, or its external holder (#12, ADR 0019,
// Figma 222:1219). Also where Add a spool opens filled in from a slot no spool has.

import { useEffect, useRef, useState } from "react";
import type { Slot } from "./printers";

/** A spool as the filament service names it for a slot. */
export type TaggedSpool = { code: string; color_name: string | null; remaining_weight_grams: number };

/** The place the filament service has for a slot: "H2D Workshop A" and its position. */
export type SlotPlace = { id: string; name: string; position: number | null };

export type SlotSpool =
  | { state: "reading" }
  | { state: "unread" }
  | { state: "none" }
  | { state: "found"; spool: TaggedSpool };

export type SlotAnswer = { spool: SlotSpool; place: SlotPlace | null };

/** Where a slot is, as the printer card knows it: its unit's name and the printer's id for that unit. */
export type SlotUnit = { name?: string; id?: number };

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

/**
 * The spool with the slot's tag, or for a slot with none the spool you put in its place, and the
 * place the slot is, read when the slot's details open. `assigned` shows a spool just put there.
 */
export function useSlotSpool(
  slot: Slot,
  printerId: string,
  unit: SlotUnit,
): SlotAnswer & { assigned: (spool: TaggedSpool) => void } {
  const [answer, setAnswer] = useState<SlotAnswer>({ spool: { state: "reading" }, place: null });
  const asked = askedOf(slot, printerId, unit);
  const tagged = Boolean(slot.tag);
  const latest = useRef({ asked, tagged });
  useEffect(() => {
    latest.current = { asked, tagged };
  }, [asked, tagged]);
  useEffect(() => {
    if (!asked) {
      setAnswer({ spool: { state: "none" }, place: null });
      return;
    }
    let current = true;
    setAnswer({ spool: { state: "reading" }, place: null });
    fetch(`/api/filament/printer-slot?${asked}`, {
      credentials: "same-origin",
      headers: { Accept: "application/json" },
    })
      .then(async (response) => {
        if (!response.ok) throw new Error(String(response.status));
        const body = (await response.json()) as {
          spool: TaggedSpool | null;
          placed: TaggedSpool | null;
          place: SlotPlace | null;
        };
        const known = tagged ? body.spool : body.placed;
        const spool: SlotSpool = known ? { state: "found", spool: known } : { state: "none" };
        if (current) setAnswer({ spool, place: body.place ?? null });
      })
      .catch(() => {
        if (current) setAnswer({ spool: { state: "unread" }, place: null });
      });
    return () => {
      current = false;
    };
  }, [asked, tagged]);
  // An assignment that finishes after the slot's tag or place changed answers an older question.
  const assigned = (spool: TaggedSpool) => {
    if (latest.current.tagged || latest.current.asked !== asked) return;
    setAnswer((now) => ({ ...now, spool: { state: "found", spool } }));
  };
  return { ...answer, assigned };
}

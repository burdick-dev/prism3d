// Which of your spools a printer's slot holds, asked of the filament service by the slot's RFID
// tag (#12, Figma 222:1219), and where Add a spool opens filled in from a slot no spool has.

import { useEffect, useState } from "react";
import type { Slot } from "./printers";

/** A spool as the filament service names it for a slot. */
export type TaggedSpool = { number: number; color_name: string | null; remaining_weight_grams: number };

export type SlotSpool =
  | { state: "reading" }
  | { state: "unread" }
  | { state: "none" }
  | { state: "found"; spool: TaggedSpool };

/** Where Add a spool opens in the filament app, filled in from this slot. */
export function addFromSlotHref(slot: Slot, printerId: string, unit: string | undefined): string {
  const params = new URLSearchParams({ printer: printerId, slot: String(slot.index) });
  if (unit) params.set("unit", unit);
  if (slot.external) params.set("external", "1");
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

/** The spool with the slot's tag, read when the slot's details open. */
export function useSlotSpool(tag: Slot["tag"]): SlotSpool {
  const [answer, setAnswer] = useState<SlotSpool>({ state: "reading" });
  const kind = tag?.kind;
  const value = tag?.value;
  useEffect(() => {
    if (!kind || !value) return;
    let current = true;
    setAnswer({ state: "reading" });
    const params = new URLSearchParams({ tag_kind: kind, tag: value });
    fetch(`/api/filament/printer-slot?${params}`, {
      credentials: "same-origin",
      headers: { Accept: "application/json" },
    })
      .then(async (response) => {
        if (!response.ok) throw new Error(String(response.status));
        const body = (await response.json()) as { spool: TaggedSpool | null };
        if (current) setAnswer(body.spool ? { state: "found", spool: body.spool } : { state: "none" });
      })
      .catch(() => {
        if (current) setAnswer({ state: "unread" });
      });
    return () => {
      current = false;
    };
  }, [kind, value]);
  return answer;
}

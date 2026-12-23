// A spool a printer reports in a slot (#12): the spool that has its RFID tag, the catalog color
// its description matches, and the place the slot is (an AMS and its position, or an external
// holder), so Add a spool can open filled in from it.

import type { RequestContext } from "@prism3d/shared/runtime";
import { read } from "./catalog";

export type PrinterSlot = {
  placed?: { code: string } | null;
  spool: { code: string; color_name: string | null; remaining_weight_grams: number } | null;
  color: { filament_id: string; color_id: string } | null;
  place: { code: string; name: string; position: number | null } | null;
  placement_review?: unknown;
};

/** The slot's parameters the filament service answers from, as the printer card sends them. */
const ASKED = ["tag_kind", "tag", "brand", "product", "color", "printer", "unit_id", "slot", "holder"];

export function getPrinterSlot(params: URLSearchParams, context: RequestContext): Promise<PrinterSlot> {
  const asked = new URLSearchParams();
  for (const name of ASKED) {
    const value = params.get(name);
    if (value) asked.set(name, value);
  }
  return read<PrinterSlot>(`/api/filament/printer-slot?${asked}`, context);
}

/**
 * A slot whose spool is being added travels through the catalog as one `from` parameter, so
 * choosing another color keeps its tag, place and what is left. These read and carry it.
 */
export const fromOf = (search: string) => new URLSearchParams(search).get("from") ?? "";

export function withFrom(href: string, from: string): string {
  if (!from) return href;
  return `${href}${href.includes("?") ? "&" : "?"}${new URLSearchParams({ from })}`;
}

/** The slot's own parameters, without a color chosen in the catalog. */
export function slotOnly(params: URLSearchParams): string {
  const slot = new URLSearchParams(params);
  slot.delete("chosen_filament");
  slot.delete("chosen_color");
  return slot.toString();
}

/** Where the slot is, as Add a spool names it: "AMS 1 › Slot 3", or "External spool". */
export function slotPath(params: URLSearchParams): string {
  if (params.get("external")) return "External spool";
  const slot = `Slot ${params.get("slot") ?? "?"}`;
  const unit = params.get("unit");
  return unit ? `${unit} › ${slot}` : slot;
}

/** The slot's percent left, or `null` when the printer did not say. */
export function slotPercent(params: URLSearchParams): number | null {
  const text = params.get("remaining");
  const percent = text === null ? Number.NaN : Number(text);
  return Number.isFinite(percent) && percent >= 0 && percent <= 100 ? percent : null;
}

// AMS units and external holders as Places draws them (ADR 0019): grouped under the printer that
// reports them, and AMS units no printer reports now on their own. Nothing here renders.

import { counted } from "./format";
import type { Chip, PlaceCard, PlacePrinter } from "./places";

/** A printer with the AMS units attached to it and its external holders, in your order. */
export type PrinterGroup = { printer: PlacePrinter; units: PlaceCard[]; holders: PlaceCard[] };

/** Storage in your order, dryers among it; the printers; and AMS units no printer reports now. */
export type Layout = { storage: PlaceCard[]; printers: PrinterGroup[]; detached: PlaceCard[] };

const inPrinter = (place: PlaceCard) => place.kind === "ams" || place.kind === "external";

/** Whether the place sits under a printer on Places: an attached AMS or a holder of a printer it still has. */
const grouped = (place: PlaceCard) => place.printer !== null && (place.kind === "external" || place.attached);

export function layout(places: PlaceCard[]): Layout {
  const printers = new Map<string, PrinterGroup>();
  for (const place of places.filter(grouped)) {
    const printer = place.printer as PlacePrinter;
    const group = printers.get(printer.id) ?? { printer, units: [], holders: [] };
    (place.kind === "ams" ? group.units : group.holders).push(place);
    printers.set(printer.id, group);
  }
  return {
    storage: places.filter((place) => !inPrinter(place)),
    printers: [...printers.values()],
    detached: places.filter((place) => inPrinter(place) && !grouped(place)),
  };
}

/** "Bambu Lab H2D · 4 spools": every spool in its AMS units and on its holders. */
export function printerSummary(group: PrinterGroup): string {
  const spools = [...group.units, ...group.holders].reduce((sum, place) => sum + place.spools.length, 0);
  return [group.printer.model, counted(spools, "spool", "spools")].filter(Boolean).join(" · ");
}

/** "AMS HT · not attached · last on H2D Workshop", for an AMS no printer reports now. */
export function detachedSummary(place: PlaceCard): string {
  const kind = place.kind === "ams" ? (place.unit_model ?? "AMS") : "External holder";
  const last = place.printer ? [`last on ${place.printer.name}`] : [];
  return [kind, place.kind === "ams" ? "not attached" : "printer removed", ...last].join(" · ");
}

/** "AMS 2 Pro · printer offline": an attached AMS's model, and whether its printer is offline. */
export function amsDetail(place: PlaceCard): string {
  const offline = place.printer?.offline ? ["printer offline"] : [];
  return [...(place.unit_model ? [place.unit_model] : []), ...offline].join(" · ");
}

/** What the printer reports at `position` (null on an external holder) when it differs from the spool there. */
export const reportedAt = (place: PlaceCard, position: number | null) =>
  place.reported.find((reported) => reported.position === position)?.filament ?? null;

/** "Reported Orange PETG here" (Figma 232:2159). */
export const reportedLine = (filament: string) => `Reported ${filament} here`;

const noteWords: Record<string, string> = {
  may_be_on_external_holder: "Its spool may be on the external holder.",
};

/** What the printer's report cannot settle about `position` (null on an external holder), in words. */
export const noteAt = (place: PlaceCard, position: number | null): string | null => {
  const found = place.notes.find((note) => note.position === position);
  return found ? (noteWords[found.note] ?? null) : null;
};

export type Position = { position: number; spools: Chip[] };

/** An AMS's positions, 1 first, with the spools in each; `all` false keeps only those holding one. */
export function positionsOf(place: PlaceCard, all = true): Position[] {
  const count = place.positions ?? 0;
  return Array.from({ length: count }, (_, i) => ({
    position: i + 1,
    spools: place.spools.filter((spool) => spool.position === i + 1),
  })).filter((cell) => all || cell.spools.length > 0);
}

/** The spools in an AMS with no position yet. */
export const noPosition = (place: PlaceCard) =>
  place.spools.filter((spool) => spool.position === null || spool.position > (place.positions ?? 0));

/** "AMS · on H2D Workshop · 4 positions", or "External holder", as Move lists it. */
export function moveDetail(place: PlaceCard): string {
  if (place.kind !== "ams") return "External holder";
  const where = place.attached && place.printer ? `on ${place.printer.name}` : "not attached";
  return ["AMS", where, counted(place.positions ?? 0, "position", "positions")].join(" · ");
}

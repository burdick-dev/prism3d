// AMS units and external holders as Places draws them (ADR 0019): grouped under the printer that
// reports them, and AMS units no printer reports now on their own. Nothing here renders.

import { isPrinterPlace } from "../../../../../shared/web/src/filament-place";
import { counted } from "./format";
import type { Chip, PlaceCard, PlacePrinter } from "./places";

/** A printer's last reading, independent of the inventory spool recorded in its place. */
export type PrinterReading = {
  position: number | null;
  seen_at: string;
  loaded: boolean;
  color: string | null;
  material: string | null;
  remaining: number | null;
  linked_code: string | null;
};

export const readingAt = (place: PlaceCard, position: number | null) =>
  place.readings?.find((reading) => reading.position === position);

/** A printer with the AMS units attached to it and its external holders, in your order. */
export type PrinterGroup = { printer: PlacePrinter; units: PlaceCard[]; holders: PlaceCard[] };

/** Storage in your order, dryers among it; the printers; and AMS units no printer reports now. */
export type Layout = { storage: PlaceCard[]; printers: PrinterGroup[]; detached: PlaceCard[] };

export const inPrinter = (place: Pick<PlaceCard, "kind">) => isPrinterPlace(place.kind);

/** An old holder can still contain inventory, but no longer feeds a printer. */
const grouped = (place: PlaceCard) => place.printer !== null && place.attached;

/** A current holder with no sensor reading is driven by inventory, not by the printer. */
export const manualHolder = (place: PlaceCard) =>
  place.kind === "external" && grouped(place) && place.readings?.length === 0;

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

function printerState(printer: PlacePrinter) {
  if (printer.offline) return "Offline · last reported";
  if (printer.job_state === "printing") return "Printing";
  if (printer.job_state === "paused") return "Paused";
  return "Online";
}

export function printerSummary(group: PrinterGroup): string {
  const places = [...group.units, ...group.holders];
  const assigned = places.reduce((sum, place) => sum + place.spools.length, 0);
  const summary = places.some((place) => place.readings?.length)
    ? printerState(group.printer)
    : counted(assigned, "spool", "spools");
  return [group.printer.model, summary].filter(Boolean).join(" · ");
}

/** "AMS HT · not attached · last on H2D Workshop", for an AMS no printer reports now. */
export function detachedSummary(place: PlaceCard): string {
  const kind = place.kind === "ams" ? (place.unit_model ?? "AMS") : "External holder";
  const last = place.printer ? [`last on ${place.printer.name}`] : [];
  return [kind, place.kind === "ams" || place.printer ? "not attached" : "printer removed", ...last].join(" · ");
}

/** A sensor and a stock record answer different questions. Never infer one from the other. */
export function slotState(place: PlaceCard, position: number | null) {
  const reading = readingAt(place, position);
  const assigned = place.spools.filter((s) => s.position === position);
  if (!reading) return null;
  if (!assigned.length) return reading.loaded ? "Not assigned" : null;
  if (!reading.loaded || reportedAt(place, position)) return "Mismatch";
  if (reading.linked_code && !assigned.some((s) => s.code === reading.linked_code)) return "Mismatch";
  return "Assigned";
}

/** Count occupied positions, not inventory records or unpositioned spools. */
export function amsDetail(place: PlaceCard): string {
  if (place.readings?.length) {
    const loaded = place.readings.filter((r) => r.loaded).length;
    const assigned = positionsOf(place, false);
    const review = assigned.filter((cell) => slotState(place, cell.position) === "Mismatch").length;
    const counts = `${loaded} loaded · ${assigned.length} assigned`;
    return [place.unit_model, counts, review ? `${review} to review` : null].filter(Boolean).join(" · ");
  }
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

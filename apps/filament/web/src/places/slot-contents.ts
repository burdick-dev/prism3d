import { html, nothing } from "lit";
import { grams } from "../data/format";
import type { Chip, PlaceCard } from "../data/places";
import {
  manualHolder,
  type PrinterReading,
  readingAt,
  reportedAt,
  reportedLine,
  slotState,
} from "../data/printer-places";
import { link } from "../link";
import { materialName } from "../material";
import { swatch } from "../swatch";
import { chips, spoolHref } from "./place-grid";

type Slot = {
  place: PlaceCard;
  position: number | null;
  name: string;
  spools: Chip[];
  choose: (() => void) | undefined;
};

/** Keep printer telemetry distinct from inventory and its recorded weight. */
function printerReading(reading: PrinterReading, assigned = false) {
  const material = reading.material ? materialName(reading.material) : "Loaded";
  const percent = reading.remaining !== null ? ` · ${Math.round(reading.remaining)}%` : "";
  const rfid = reading.linked_code ? " · RFID" : "";
  return html`<span class="filament-places-slot-reading slot-reading">
    ${swatch({ hex: reading.color, size: assigned ? 16 : 24 })}
    <span>${`${assigned ? "Printer: " : ""}${material}${percent}${rfid}`}</span>
  </span>`;
}

function reportTile(reading: PrinterReading) {
  if (!reading.loaded) return html`<span>Printer reports empty</span>`;
  const details = reading.material || reading.color || reading.remaining !== null;
  return html`${printerReading(reading)}<small class="filament-places-note">${details ? "Reported by printer" : "Printer gave no details"}</small>`;
}

function mismatch({ spools, choose }: Slot, reading: PrinterReading) {
  // A known RFID owner already here must be corrected on its spool, not linked to another roll.
  const owner = spools.find((spool) => spool.code === reading.linked_code);
  const review = owner ?? (!reading.loaded ? spools[0] : null);
  const action = reading.linked_code ? `Use RFID spool ${reading.linked_code}` : "Review mismatch →";
  return html`<div class="filament-places-slot-loaded slot-loaded">${reportTile(reading)}</div>
    ${spools.map((spool) =>
      link(
        spoolHref(spool.code),
        `Recorded here: ${spool.color?.name ?? "Unknown color"} · ${spool.code} · ${grams(spool.remaining_grams)}`,
        { className: "filament-places-slot-warning slot-warning" },
      ),
    )}
    ${
      review
        ? link(spoolHref(review.code), "Review mismatch →", { className: "filament-places-reported place-reported" })
        : choose
          ? html`<button type="button" class="filament-places-reported place-reported" @click=${choose}>${action}</button>`
          : nothing
    }`;
}

export function slotContents(slot: Slot) {
  const { place, position, spools, choose } = slot;
  if (manualHolder(place)) return manualSlot(slot);
  const reading = readingAt(place, position);
  if (reading && slotState(place, position) === "Mismatch") return mismatch(slot, reading);
  if (!reading?.loaded) return withoutLoad(slot);
  if (!spools.length) return unassignedLoad(reading, choose);
  return html`${chips(spools)}${printerReading(reading, true)}`;
}

function unassignedLoad(reading: PrinterReading, choose: Slot["choose"]) {
  if (!choose) return html`<div class="filament-places-slot-loaded slot-loaded">${reportTile(reading)}</div>`;
  return html`<button type="button" class="filament-places-slot-loaded slot-loaded" @click=${choose}>
    ${reportTile(reading)}
    <span>${reading.linked_code ? `Use RFID spool ${reading.linked_code}` : "Assign spool"} →</span>
  </button>`;
}

function manualSlot({ spools, choose, name }: Slot) {
  return html`
    ${
      spools.length
        ? html`${chips(spools)}
      ${choose ? html`<button type="button" class="text-link" @click=${choose}>Change spool</button>` : nothing}`
        : choose
          ? html`<button type="button" class="filament-places-empty place-empty" aria-label=${`Assign a spool to ${name}`} @click=${choose}>
        No spool assigned
      </button>`
          : html`<span class="filament-places-empty place-empty">No spool assigned</span>`
    }
    <p class="filament-places-note place-note">
      This printer doesn’t report what’s on its holder. Its card shows the spool assigned here.
    </p>`;
}

function withoutLoad({ place, position, spools, choose, name }: Slot) {
  const reported = reportedAt(place, position);
  return html`
    ${spools.length ? chips(spools) : nothing}
    ${reported ? reportAction(reportedLine(reported), choose) : nothing}
    ${!spools.length && !reported ? emptySlot(name, !!place.readings, choose) : nothing}`;
}

function reportAction(label: string, choose: Slot["choose"]) {
  return choose
    ? html`<button type="button" class="filament-places-reported place-reported" @click=${choose}>${label}</button>`
    : html`<span class="filament-places-reported place-reported">${label}</span>`;
}

function emptySlot(name: string, unknown: boolean, choose: Slot["choose"]) {
  if (!choose)
    return html`<span class="filament-places-empty place-empty">${unknown ? "Not reported" : "Empty"}</span>`;
  return html`<button type="button" class="filament-places-empty place-empty" aria-label=${`Assign a spool to ${name}`} @click=${choose}>
    ${unknown ? "Assign a spool" : "Empty"}
  </button>`;
}

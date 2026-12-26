import type { BrowserRuntime, ReadValue } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { guard } from "lit/directives/guard.js";
import { keyed } from "lit/directives/keyed.js";
import { styleMap } from "lit/directives/style-map.js";
import { until } from "lit/directives/until.js";
import { bambuControlCopy } from "../../fleet-data/bambu-control-copy";
import { filamentRows, filamentTitle, slotPlace, textOn } from "../../fleet-data/filament";
import { materialName } from "../../fleet-data/material";
import type { Filament, Slot } from "../../fleet-data/printers";
import { placeMessage } from "./messages";
import { addFromSlotHref, type InventoryAnswer, type SlotPlace } from "./slot-inventory";
import type { Tile } from "./slots";

export type SlotRead = ReadValue<InventoryAnswer>;
export type DetailOptions = {
  id: string;
  tile: Tile;
  slot: Slot;
  printerId: string;
  runtime: BrowserRuntime;
  inventory: SlotRead;
  retry: () => void;
  assign?: (place: SlotPlace) => void;
  monitoring: boolean;
  edit?: () => void;
};

export function slotDetails(options: DetailOptions) {
  const { id, tile, slot, inventory } = options;
  const { unit, message } = tile;
  const place = readAnswer(inventory)?.place;
  const position = slotPlace(slot, unit.name);
  const placeLine = place
    ? place.position === null
      ? place.name
      : `Position ${place.position} · ${place.name}`
    : position;
  return html`<section id=${id} class="printers-filament-details" aria-label=${`Filament in ${position}`}>
    ${header(slot, placeLine)}
    ${message ? placeMessage(message, "slot") : nothing}
    <dl class="printers-filament-rows">
      ${filamentRows(slot).map(
        ([label, value]) => html`<div class="printers-filament-row">
        <dt class="printers-filament-term">${label}</dt><dd class="printers-filament-value">${value}</dd></div>`,
      )}
      ${slot.remaining != null ? remaining(slot.remaining) : nothing}
    </dl>
    ${source(slot.filament)}
    ${spoolBox(options)}
    ${options.monitoring ? monitoring(options.edit) : nothing}
  </section>`;
}

function header(slot: Slot, place: string) {
  const tone = slot.color ? textOn(slot.color) : "";
  return html`<header class=${`printers-filament-band ${tone}`}
    style=${styleMap({ backgroundColor: slot.color ?? undefined })}>
    <h4 class="printers-filament-band-title">${filamentTitle(slot)}</h4>
    ${slot.filament?.brand ? html`<span class=${`printers-filament-brand ${tone}`}>${slot.filament.brand}</span>` : nothing}
    <p class="printers-filament-band-place">${place}</p>
  </header>`;
}

function remaining(percent: number) {
  const rounded = Math.round(percent);
  return html`<div class="printers-filament-row">
    <dt class="printers-filament-term">Remaining</dt><dd class="printers-filament-value">${rounded}%</dd>
    <b class="printers-filament-detail-meter" aria-hidden="true"><b class="printers-filament-detail-meter-fill"
      style=${styleMap({ width: `${rounded}%` })}></b></b>
  </div>`;
}

function source(filament: Filament | undefined) {
  if (!filament?.cataloged) return nothing;
  return html`<p class="printers-filament-source">Details from the
    <a class="external-link" href="https://openfilamentdatabase.org" target="_blank" rel="noreferrer">Open Filament Database <span aria-hidden="true">↗</span></a>.
  </p>`;
}

function monitoring(edit: DetailOptions["edit"]) {
  return html`<div class="printers-filament-monitoring">
    <strong>${bambuControlCopy.monitoringOnly}</strong>
    <p class="printers-filament-monitoring-copy">Filament details are read-only here. Readings keep updating.</p>
    ${edit ? html`<button type="button" class="link-chip printers-filament-monitoring-edit" @click=${edit}>Open Edit printer</button>` : nothing}
  </div>`;
}

export function readAnswer(inventory: SlotRead) {
  return inventory.status === "ready" || inventory.status === "failed" ? inventory.data : undefined;
}

/** A failed read may retain a real spool, but cannot confirm that a holder is unassigned. */
export function heldAnswer(inventory: SlotRead) {
  const answer = readAnswer(inventory);
  return answer?.place && (inventory.status !== "failed" || answer.spool) ? answer : undefined;
}

export function notInstalled() {
  return html`<p class="printers-filament-holder-status" role="status" aria-label="Filament not installed">
    Filament is not installed.
  </p>`;
}

function spoolBox(options: DetailOptions) {
  const { inventory, retry } = options;
  return html`<div class="printers-filament-spool">
    ${inventory.status === "not-installed" ? notInstalled() : availableSpool(options)}
    ${
      inventory.status === "failed" && readAnswer(inventory)?.spool && !options.slot.unreported
        ? html`<p class="printers-filament-spool-copy" role="alert">Spool may be out of date. <button type="button" class="link-chip" @click=${retry}>Try again</button></p>`
        : nothing
    }
  </div>`;
}

function availableSpool(options: DetailOptions) {
  const { inventory, runtime, retry, slot, assign } = options;
  const answer = readAnswer(inventory);
  if (inventory.status === "loading") return spoolLoading();
  const edit = inventory.status === "ready" ? assign : undefined;
  const place = !slot.tag ? answer?.place : null;
  if (answer?.spool) {
    return html`${publishedSpool(runtime, answer.spool.code, slot.material)}
      ${edit && place ? assignButton("Assign a different spool", () => edit(place)) : nothing}`;
  }
  if (inventory.status !== "ready") return unavailable(retry);
  return unmatched(options, edit, place);
}

function unavailable(retry?: () => void) {
  return html`<p class="printers-filament-spool-copy" role="alert" aria-label="Filament unavailable">Your spools can't be read right now.
    ${retry ? html`<button type="button" class="link-chip" @click=${retry}>Try again</button>` : nothing}
  </p>`;
}

function unmatched(
  { slot, tile, printerId }: DetailOptions,
  assign: DetailOptions["assign"],
  place: SlotPlace | null | undefined,
) {
  const message = slot.tag
    ? "Not in your spools yet. No spool has this slot's RFID tag."
    : slot.loaded
      ? "No RFID tag, so this slot can't be matched to a spool yet."
      : "No spool is assigned to it.";
  return html`<p class="printers-filament-spool-copy">${message}</p>
    ${assign && place ? assignButton("Assign a spool…", () => assign(place)) : nothing}
    ${
      assign
        ? html`<a class="link-chip printers-filament-spool-action" href=${addFromSlotHref(slot, printerId, tile.unit)}>
      ${slot.tag ? "Add this spool →" : "Add a spool →"}</a>`
        : nothing
    }`;
}

function assignButton(label: string, action: () => void) {
  return html`<button type="button" class="link-chip printers-filament-spool-action" @click=${action}>${label}</button>`;
}

function spoolLoading() {
  return html`<p class="printers-filament-spool-copy" role="status">Looking for its spool…</p>`;
}

/** Place the published stock view, never a copy of it. Replacing a code also discards pending placement. */
function publishedSpool(runtime: BrowserRuntime, code: string, material: string | null) {
  return keyed(
    code,
    guard([runtime, code, material], () => until(placeSpool(runtime, code, material), spoolLoading())),
  );
}

async function placeSpool(runtime: BrowserRuntime, code: string, material: string | null) {
  try {
    const spool = await runtime.place("filament", "filament-spool");
    spool.setAttribute("spool-code", code);
    if (material) spool.setAttribute("material-label", materialName(material));
    return spool;
  } catch {
    return unavailable();
  }
}

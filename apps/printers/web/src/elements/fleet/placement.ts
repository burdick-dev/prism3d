import type { Access } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { guard } from "lit/directives/guard.js";
import { repeat } from "lit/directives/repeat.js";
import type { CameraPlayback } from "../../fleet-data/camera-fleet";
import { duration } from "../../fleet-data/card-text";
import {
  estimatedPrintTotal,
  type FleetResults,
  type FleetView,
  isTotalOrder,
  printerCount,
  type StatusFilter,
} from "../../fleet-data/fleet";
import type { FleetPrinter } from "../../fleet-data/fleet-printer";
import type { Printer } from "../../fleet-data/printers";
import type { PrusaLink } from "../../fleet-data/prusa-links";
import { publication } from "../../fleet-data/publication";
import type { FleetLayout } from "../../settings/preferences";
import type { ChangeFleet } from "./toolbar";
import type { FleetVisit } from "./visit";

export type FleetPlacement = {
  host: HTMLElement;
  visit: FleetVisit;
  results: FleetResults;
  layout: FleetLayout;
  links: ReadonlyMap<string, PrusaLink>;
  access: Access;
  cloudAvailable: boolean;
  playback: ReadonlyMap<string, CameraPlayback>;
  interval: number;
  maxFps: number | null;
};

type ListOptions = {
  hasPrinters: boolean;
  loading: boolean;
  hidden: number;
  add: () => void;
  change: ChangeFleet;
};

export function fleetCards(fleet: FleetPlacement, options: ListOptions) {
  const { hasPrinters, loading, hidden, add, change } = options;
  const { results, visit, access } = fleet;
  if (loading) return html`<p class="quiet" role="status">Loading printers.</p>`;
  if (!results.shown.length) {
    if (hasPrinters && (results.searching || hidden)) return nothing;
    return empty(hasPrinters, access.role === "admin", results, visit.filters, add, change);
  }
  if (!results.groups.length) return grid(results.shown, fleet);
  return html`<div class="printers-fleet-groups">
    ${repeat(
      results.groups,
      ({ key }) => key,
      ({ label, printers }) => html`
      <section aria-label=${label}>
        <h2 class="printers-fleet-group-heading">${label} <span class="printers-fleet-group-count">· ${printerCount(printers.length)}</span></h2>
        ${grid(printers, fleet)}
      </section>`,
    )}
  </div>`;
}

const emptyStatus: Record<StatusFilter, string> = {
  all: "No matching printers",
  attention: "No printers need attention",
  printing: "No printers are printing",
  idle: "No idle printers",
  offline: "No offline printers",
};

const groupLabels = { none: "groups", model: "models", brand: "brands", location: "locations" };

function empty(
  hasPrinters: boolean,
  admin: boolean,
  results: FleetResults,
  view: FleetView,
  add: () => void,
  change: ChangeFleet,
) {
  if (!hasPrinters)
    return html`<section class="empty printers-fleet-empty">
    <h2>No printers yet</h2>
    ${
      admin
        ? html`<p>Add a printer to see its job and temperatures.</p>
      <button type="button" @click=${add}>Add printer</button>`
        : nothing
    }
  </section>`;
  if (results.only)
    return html`<section class="empty printers-fleet-empty">
    <h2>No matching printers</h2>
    <p>No printers in ${results.only.label} match this view.</p>
    <button type="button" class="printers-fleet-clear" @click=${() => change({ only: null })}>Show all ${groupLabels[view.groupBy]}</button>
  </section>`;
  return html`<section class="empty printers-fleet-empty">
    <h2>${emptyStatus[view.status]}</h2>
    ${
      view.status === "all" && view.hideOffline
        ? html`<button type="button" class="printers-fleet-clear"
      @click=${() => change({ hideOffline: false })}>Show offline printers</button>`
        : nothing
    }
  </section>`;
}

function grid(shown: readonly FleetPrinter[], fleet: FleetPlacement) {
  const classes = fleet.layout === "cameras" ? "camera-grid printers-fleet-camera-grid" : "cards printers-fleet-cards";
  return html`<section class=${classes}>
    ${repeat(
      shown,
      ({ id }) => id,
      (printer) => placeCard(printer, fleet),
    )}
  </section>`;
}

function totalLabel(printer: Printer) {
  const total = estimatedPrintTotal(printer);
  return total === null ? "Estimated total unavailable" : `Estimated total: ${duration(total)}`;
}

function placeCard(printer: FleetPrinter, fleet: FleetPlacement) {
  const { host, visit, results, layout, links, access, cloudAvailable, playback, interval, maxFps } = fleet;
  const id = printer.id;
  const link = links.get(id);
  const mode = layout === "cameras" ? visit.mode(id) : "card";
  const full = layout === "cameras" || visit.details(id, layout);
  const cameraOpen = layout === "cameras" ? !visit.muted.has(id) : visit.open.has(id);
  const stream =
    visit.floating?.id === id ? "floating" : (playback.get(id) ?? (layout === "cameras" ? "pause" : "live"));
  const printTotal =
    results.searching ||
    visit.filters.status !== "printing" ||
    !isTotalOrder(visit.filters.printOrder) ||
    "snapshot" in printer
      ? undefined
      : totalLabel(printer);
  return guard(
    [printer, link, access, cloudAvailable, mode, layout, full, cameraOpen, stream, interval, maxFps, printTotal],
    () =>
      publication(host, "printers-card", {
        attributes: { "printer-id": id },
        properties: {
          printer,
          link,
          access,
          cloudAvailable,
          mode,
          layout,
          expanded: full,
          cameraOpen,
          playback: stream,
          interval,
          maxFps,
          printTotal,
        },
      }),
  );
}

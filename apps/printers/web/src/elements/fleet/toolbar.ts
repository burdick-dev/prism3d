import { html, nothing } from "lit";
import { live } from "lit/directives/live.js";
import { type FleetResults, type FleetView, printerCount, type StatusFilter } from "../../fleet-data/fleet";
import type { FleetPrinter } from "../../fleet-data/fleet-printer";
import { fleetCounts } from "../../fleet-data/printers";
import { type FleetLayout, fleetLayouts } from "../../settings/preferences";

export type ChangeFleet = (change: Partial<FleetView>) => void;

const statuses = [
  ["all", "All printers"],
  ["attention", "Needs attention", "Attention"],
  ["printing", "Printing"],
  ["idle", "Idle"],
  ["offline", "Offline"],
] as const;

export function statusFilters(
  printers: readonly FleetPrinter[],
  selected: StatusFilter,
  searching: boolean,
  change: ChangeFleet,
) {
  const counts = { all: printers.length, ...fleetCounts(printers) };
  return html`<section class="printers-fleet-counts" aria-label="Fleet">
    ${statuses.map(
      ([status, label, short]) => html`<button class="printers-fleet-count ${status}"
      type="button" aria-label=${`${label}: ${counts[status]}`} aria-pressed=${!searching && selected === status}
      ?disabled=${searching} @click=${() => change({ status })}>
      <span class="printers-fleet-count-label">
        ${status === "all" ? nothing : html`<i class="printers-fleet-count-dot ${status}" aria-hidden="true"></i>`}
        <span class="printers-fleet-long">${label}</span><span class="printers-fleet-short">${short ?? label}</span>
      </span>
      <strong class="printers-fleet-count-value">${counts[status]}</strong>
    </button>`,
    )}
  </section>`;
}

const icons = {
  cards: "M2 2h4v4H2zM10 2h4v4h-4zM2 10h4v4H2zM10 10h4v4h-4z",
  compact: "M2 3h12M2 8h12M2 13h12",
  cameras: "M2 5h3l1-2h4l1 2h3v8H2zM10 9a2 2 0 1 0-4 0 2 2 0 0 0 4 0z",
};

type Toolbar = {
  id: string;
  hasPrinters: boolean;
  view: FleetView;
  results: FleetResults;
  layout: FleetLayout;
  hidden: number;
  change: ChangeFleet;
  selectLayout: (layout: FleetLayout) => void;
};

function count(shown: number, searching: boolean, hidden: number) {
  if (hidden) return `${shown} of ${printerCount(shown + hidden)} · ${hidden} without a camera hidden`;
  if (searching && shown === 0) return "No matching printers";
  return `${printerCount(shown)}${searching ? " found" : ""}`;
}

function layoutSwitch({ layout, selectLayout }: Toolbar) {
  return html`<fieldset class="printers-fleet-layout-switch fleet-layout-switch" data-layout=${layout} aria-label="Fleet view">
    ${(["cards", "compact", "cameras"] as const).map(
      (key) => html`<button type="button" class="printers-fleet-layout-button" aria-pressed=${layout === key}
      data-fleet-layout=${key} @click=${(event: Event) => {
        if (event.currentTarget instanceof HTMLElement) event.currentTarget.focus({ preventScroll: true });
        selectLayout(key);
      }}>
      <svg class="printers-fleet-layout-icon" viewBox="0 0 16 16" aria-hidden="true" focusable="false"><path d=${icons[key]}></path></svg>${fleetLayouts[key]}
    </button>`,
    )}
  </fieldset>`;
}

export function toolbar(options: Toolbar) {
  const { hasPrinters, results, hidden } = options;
  return html`<div class="printers-fleet-overview">
    <div class="printers-fleet-toolbar">
      ${search(options)}
      <div class="printers-fleet-result-line">
        ${
          hasPrinters
            ? html`<div class="printers-fleet-results">
          <h2 class="printers-fleet-result-count" aria-live="polite">${count(results.shown.length, results.searching, hidden)}</h2>
          ${results.searching && !results.shown.length ? html`<p>Try another printer name or model.</p>` : nothing}
        </div>`
            : nothing
        }
        ${layoutSwitch(options)}
      </div>
      ${hasPrinters ? controls(options) : nothing}
    </div>
  </div>`;
}

function search({ id, view, results, change }: Toolbar) {
  return html`<div class="text-field printers-fleet-search">
    <label class="printers-fleet-search-label" for=${id}>Find a printer</label>
    <div class="printers-fleet-search-field">
      <input id=${id} class="text-field printers-fleet-search-input" .value=${live(view.query)} @input=${(
        event: Event,
      ) => {
        if (event.currentTarget instanceof HTMLInputElement) change({ query: event.currentTarget.value });
      }} placeholder="Find a printer" aria-label="Find a printer" aria-describedby=${`${id}-hint`}>
      ${
        view.query
          ? html`<button type="button" class="printers-fleet-clear" @click=${(event: Event) => {
              change({ query: "" });
              if (event.currentTarget instanceof HTMLElement)
                event.currentTarget.ownerDocument.getElementById(id)?.focus();
            }}>Clear search</button>`
          : nothing
      }
    </div>
    <p id=${`${id}-hint`} class="hint">${
      results.searching
        ? "Searches the whole fleet. Clear to restore filters."
        : "Search by name or model, including offline."
    }</p>
  </div>`;
}

function controls({ view, results, hidden, change }: Toolbar) {
  if (results.searching) return nothing;
  const canGroup = results.shown.length > 1;
  const singleScope = !canGroup && (results.shown.length || hidden) ? results.only : null;
  const printing = view.status === "printing";
  const all = view.status === "all";
  if (!canGroup && !singleScope && !printing && !all) return nothing;
  return html`<div class="printers-fleet-controls">
    ${canGroup ? groupBy(view, results, change) : nothing}
    ${
      singleScope
        ? html`<div class="printers-fleet-scope">
      <span class="hint">Only show: ${singleScope.label}</span>
      <button type="button" class="link" @click=${() => change({ only: null })}>Show all groups</button>
    </div>`
        : nothing
    }
    ${printing ? sort(view.printOrder, change) : nothing}
    ${
      all
        ? html`<label class="checkbox printers-fleet-toggle"><input type="checkbox" .checked=${live(view.hideOffline)}
      @change=${(event: Event) => {
        if (event.currentTarget instanceof HTMLInputElement) change({ hideOffline: event.currentTarget.checked });
      }}>Hide offline</label>`
        : nothing
    }
  </div>`;
}

const groups = { none: "None", model: "Printer model", brand: "Brand", location: "Location" };

function groupBy(view: FleetView, results: FleetResults, change: ChangeFleet) {
  return html`<label class="text-field printers-fleet-select-label">Group by
    <select aria-label="Group by" class="printers-fleet-select" .value=${live(view.groupBy)} @change=${(
      event: Event,
    ) => {
      const value = selection(event);
      if (value === "none" || value === "model" || value === "brand" || value === "location") {
        change({ groupBy: value, only: null });
      }
    }}>
      ${Object.entries(groups).map(([key, label]) => html`<option value=${key}>${label}</option>`)}
    </select>
  </label>
  ${
    view.groupBy !== "none"
      ? html`<label class="text-field printers-fleet-select-label">Only show
    <select aria-label="Only show" class="printers-fleet-select" .value=${live(results.only?.key ?? "")} @change=${(
      event: Event,
    ) => {
      const group = results.choices.find((choice) => choice.key === selection(event));
      const personal = group?.printers.every((printer) => "snapshot" in printer);
      change({ only: group ? { key: group.key, label: personal ? "this group" : group.label } : null });
    }}>
      <option value="">All groups</option>
      ${results.choices.map(({ key, label }) => html`<option value=${key}>${label}</option>`)}
    </select>
  </label>`
      : nothing
  }`;
}

function sort(order: FleetView["printOrder"], change: ChangeFleet) {
  return html`<label class="text-field printers-fleet-select-label printers-fleet-sort-label">Sort printing jobs
    <select aria-label="Sort printing jobs" class="printers-fleet-sort printers-fleet-select" .value=${live(order)} @change=${(
      event: Event,
    ) => {
      const value = selection(event);
      if (value === "soonest" || value === "latest" || value === "shortest" || value === "longest")
        change({ printOrder: value });
    }}>
      <optgroup label="Remaining print time">
        <option value="soonest">Finishing soonest</option><option value="latest">Finishing latest</option>
      </optgroup>
      <optgroup label="Estimated total print length">
        <option value="shortest">Shortest estimated total</option><option value="longest">Longest estimated total</option>
      </optgroup>
    </select>
  </label>`;
}

function selection(event: Event) {
  return event.currentTarget instanceof HTMLSelectElement ? event.currentTarget.value : undefined;
}

import { html, nothing } from "lit";
import { live } from "lit/directives/live.js";
import { openedOf, type PlaceView, type Show } from "../data/place-view";
import { materialsOf } from "../data/spool-filters";
import type { Group } from "../data/spools";
import type { Grid } from "../data/spots";
import { materialName } from "../material";
import { inputValue } from "./place-form-fields";

export type Change = (next: Partial<PlaceView>, replace?: boolean) => void;

export function viewChip(label: string, on: boolean, choose: () => void) {
  return html`<button type="button" class=${`filament-place-detail-chip filament-inventory-chip chip${on ? " on" : ""}`}
    aria-pressed=${on ? "true" : "false"} @click=${choose}>${label}</button>`;
}

export function tools(name: string, view: PlaceView, groups: Group[], change: Change) {
  const materials = materialsOf(groups);
  const prompt = `Find a spool in ${name}`;
  return html`<div class="filament-place-detail-tools spool-tools">
    <input class="filament-place-detail-search filament-search" type="search" aria-label=${prompt} placeholder=${prompt} .value=${live(view.q)}
      @input=${(event: Event) => change({ q: inputValue(event) }, true)} />
    ${
      materials.length > 1
        ? html`<div class="filament-place-detail-materials spool-materials" role="group" aria-label="Material">
      ${viewChip("All materials", !view.material, () => change({ material: null }))}
      ${materials.map((material) => viewChip(materialName(material), view.material === material, () => change({ material })))}
    </div>`
        : nothing
    }
  </div>`;
}

export function showChoices(show: Show, grid: boolean, change: Change) {
  const choose = (next: Show) => change({ show: next, filament: null, spot: null });
  return html`<div class="filament-place-detail-view spool-view" role="group" aria-label="Show">
    <span class="filament-place-detail-note">Show</span>
    ${grid ? viewChip("Columns and rows", show === "spots", () => choose("spots")) : nothing}
    ${viewChip("One row per filament", show === "filaments", () => choose("filaments"))}
    ${viewChip("Every spool", show === "every", () => choose("every"))}
  </div>`;
}

/** Say why fewer spools are shown and let a person return to the full view. */
export function openedChip(view: PlaceView, groups: Group[], grid: Grid | null, change: Change) {
  const opened = openedOf(view, groups, grid);
  if (!opened) return nothing;
  return html`<div class="filament-place-detail-view spool-view" role="group" aria-label="Only">
    <span class="filament-place-detail-note">Only</span>
    <button type="button" class="filament-place-detail-chip filament-inventory-chip chip on" aria-label=${`${opened.name}, show all again`}
      @click=${() => change(opened.back)}>${opened.name} <span aria-hidden="true">×</span></button>
  </div>`;
}

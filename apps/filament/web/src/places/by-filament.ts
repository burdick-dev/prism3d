import { html, LitElement, nothing } from "lit";
import { counted } from "../data/format";
import { type FilamentRow, filamentRows } from "../data/places";
import type { Group } from "../data/spools";
import { swatch } from "../swatch";

const FIRST_ROWS = 8;

function rowTemplate(row: FilamentRow, open: (key: string) => void) {
  return html`<li class="filament-place-detail-filament-item">
    <button type="button" class="filament-place-detail-filament-button" @click=${() => open(row.key)}>
      <span class="filament-place-detail-swatches filament-place-detail-filament-colors place-swatches" aria-hidden="true">
        ${row.colors.slice(0, 5).map((color) => swatch({ ...color, size: 20 }))}
        ${row.colors.length > 5 ? html`<small>+${row.colors.length - 5}</small>` : nothing}
      </span>
      <span class="filament-place-detail-filament-name by-filament-name">
        <strong class="filament-place-detail-filament-title">${row.name}</strong>
        <small class="filament-place-detail-note">${row.detail}</small>
      </span>
      ${row.low ? html`<span class="filament-place-detail-filament-low by-filament-low">${row.low} low</span>` : nothing}
      <span class="filament-place-detail-filament-open" aria-hidden="true">›</span>
    </button>
  </li>`;
}

class ByFilament extends LitElement {
  static override properties = {
    groups: { attribute: false },
    total: { attribute: false },
    open: { attribute: false },
  };
  declare groups: Group[] | undefined;
  declare total: number;
  declare open: ((key: string) => void) | undefined;
  private everything = false;

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const rows = filamentRows(this.groups ?? []);
    const shown = this.everything ? rows : rows.slice(0, FIRST_ROWS);
    const spools = shown.reduce((sum, row) => sum + row.spools, 0);
    return html`<section class="filament-place-detail-card filament-place-detail-filaments place-card by-filament" aria-label="By filament">
      <header class="filament-place-detail-card-head place-head"><div>
        <h2 class="filament-place-detail-card-title">By filament</h2>
        <p class="filament-place-detail-note">One row per filament with its colors. Open a row to see its spools.</p>
      </div><p class="filament-place-detail-note">${counted(rows.length, "filament", "filaments")}</p></header>
      <ul class="filament-place-detail-filament-list">${shown.map((row) => rowTemplate(row, (key) => this.open?.(key)))}</ul>
      ${
        rows.length > shown.length
          ? html`<footer class="filament-place-detail-filament-footer">
        <p class="filament-place-detail-note">Showing ${shown.length} of ${rows.length} filaments · ${spools} of ${this.total} spools</p>
        <button type="button" class="text-link" @click=${() => {
          this.everything = true;
          this.requestUpdate();
        }}>Show all →</button>
      </footer>`
          : nothing
      }
    </section>`;
  }
}

customElements.define("filament-place-filaments", ByFilament);

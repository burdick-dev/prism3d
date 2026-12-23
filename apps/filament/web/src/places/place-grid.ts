import { html, nothing } from "lit";
import type { Chip } from "../data/places";
import { chipText } from "../data/places";
import { type Cell, cells, type Grid, noSpot, spotLabel, spotWords } from "../data/spots";
import { link } from "../link";
import { swatch } from "../swatch";

export const spoolHref = (code: string) => `/filament/spools/${encodeURIComponent(code)}`;

export function chipLabel(chip: Chip, detail?: string) {
  const text = chipText(chip);
  return html`${swatch({ hex: chip.color?.hex ?? null, hexes: chip.color?.hexes })}
    <span class="filament-places-chip-label filament-place-detail-chip-label">
      <strong class="filament-places-chip-name filament-place-detail-chip-name">${text.title}<span class="listed-code"> · ${chip.code}</span></strong>
      <small class="filament-places-chip-detail filament-place-detail-chip-detail">${detail ?? text.detail}</small>
    </span>`;
}

export function spoolChip(chip: Chip, detail?: string, layout = "") {
  return link(spoolHref(chip.code), chipLabel(chip, detail), {
    className: `filament-places-chip place-chip ${layout}`,
  });
}

export function chips(spools: readonly Chip[], pairs = false) {
  return html`<div class=${`filament-places-chips place-chips${pairs ? " pairs" : ""}`}>${spools.map((chip) => spoolChip(chip))}</div>`;
}

function spot(grid: Grid, cell: Cell<Chip>) {
  return html`<section class="filament-places-spot place-spot" aria-label=${spotWords(grid, cell.column, cell.row)}>
    <h4 class="filament-places-spot-label place-spot-label">${spotLabel(grid, cell.column, cell.row)}</h4>
    ${cell.spools.length ? chips(cell.spools, grid.columns === 1) : html`<p class="filament-places-empty place-empty">Empty</p>`}
  </section>`;
}

/** Draw the shelf as it stands: columns side by side, with row 1 at the top. */
export function placeGrid(grid: Grid, spools: Chip[]) {
  const loose = noSpot(spools);
  return html`<div class="filament-places-grid place-grid" style=${`grid-template-columns: repeat(${grid.columns}, minmax(0, 1fr))`}>
    ${cells(grid, spools)
      .flat()
      .map((cell) => spot(grid, cell))}
  </div>
  ${
    loose.length
      ? html`<section class="filament-places-spot place-spot" aria-label="No spot yet">
    <h4 class="filament-places-loose place-loose">No spot yet</h4>${chips(loose, true)}
  </section>`
      : nothing
  }`;
}

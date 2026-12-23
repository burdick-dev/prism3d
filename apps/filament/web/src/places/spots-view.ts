import { html, LitElement, nothing } from "lit";
import { counted } from "../data/format";
import { colorKey, type ListedSpool } from "../data/spools";
import { type Cell, cells, type Grid, noSpot, type SpotKey, spotKey, spotLabel, spotWords } from "../data/spots";
import { swatch } from "../swatch";
import { viewChip } from "./detail-filters";

type Placed = { column: number | null; row: number | null; spool: ListedSpool };

function spot(grid: Grid, cell: Cell<Placed>, rowOnly: boolean, open: (spot: SpotKey) => void) {
  const label = rowOnly ? `Row ${cell.row}` : spotLabel(grid, cell.column, cell.row);
  const title = html`<span class="filament-place-detail-spot-title">${label}</span>`;
  if (!cell.spools.length)
    return html`<div class="filament-place-detail-spot spot-cell empty">${title}<span>Empty</span></div>`;
  const colors = new Map(
    cell.spools.flatMap(({ spool }) => (spool.color ? [[colorKey(spool.color), spool.color]] : [])),
  );
  const count = counted(cell.spools.length, "spool", "spools");
  return html`<button type="button" class="filament-place-detail-spot spot-cell"
    aria-label=${`${spotWords(grid, cell.column, cell.row)}: ${count}`} @click=${() => open(spotKey(cell.column, cell.row))}>
    ${title}
    <span class="filament-place-detail-swatches place-swatches" aria-hidden="true">
      ${[...colors.values()].slice(0, 5).map((color) => swatch({ ...color, size: 20 }))}
    </span><span>${count}</span>
  </button>`;
}

/** Show every spot, or a single bookcase on a phone. */
class SpotsView extends LitElement {
  static override properties = {
    placeName: { attribute: false },
    grid: { attribute: false },
    spools: { attribute: false },
    narrow: { attribute: false },
    open: { attribute: false },
  };
  declare placeName: string;
  declare grid: Grid | undefined;
  declare spools: ListedSpool[] | undefined;
  declare narrow: boolean;
  declare open: ((spot: SpotKey) => void) | undefined;
  private shown = 1;

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const grid = this.grid;
    const open = this.open;
    if (!grid || !open) return nothing;
    const placed = (this.spools ?? []).map((spool) => ({
      column: spool.place?.column ?? null,
      row: spool.place?.row ?? null,
      spool,
    }));
    const one = this.narrow && grid.columns > 1;
    const column = Math.min(this.shown, grid.columns);
    const rows = cells(grid, placed);
    const spots = one ? rows.flatMap((row) => row[column - 1] ?? []) : rows.flat();
    const loose = noSpot(placed).length;
    const label = one ? `Column ${column}` : "Columns and rows";
    return html`<section class="filament-place-detail-card filament-place-detail-spots place-card spots-view" aria-label=${label}>
      ${spotHeading(grid, one, label)}
      ${one ? this.columns(grid.columns, column) : nothing}
      <div class="filament-place-detail-spots-grid spots-grid"
        style=${`grid-template-columns: repeat(${one ? 1 : grid.columns}, minmax(0, 1fr))`}>
        ${spots.map((cell) => spot(grid, cell, one, open))}
      </div>
      ${
        loose
          ? html`<button type="button" class="filament-place-detail-spots-loose spots-loose" @click=${() => open("none")}>
        <span class="filament-place-detail-spot-title">No spot yet</span>
        ${loose === 1 ? "1 spool is" : `${loose} spools are`} on ${this.placeName} without a column and row. Open them to set one.
      </button>`
          : nothing
      }
    </section>`;
  }

  private columns(total: number, column: number) {
    return html`<div class="filament-place-detail-spot-columns spots-columns" role="group" aria-label="Column">
      ${Array.from({ length: total }, (_, index) => index + 1).map((value) =>
        viewChip(`Col ${value}`, value === column, () => {
          this.shown = value;
          this.requestUpdate();
        }),
      )}
    </div>`;
  }
}

function spotHeading(grid: Grid, one: boolean, label: string) {
  return html`<header class="filament-place-detail-card-head place-head"><div>
    <h2 class="filament-place-detail-card-title">${label}</h2>
    <p class="filament-place-detail-note">${
      one
        ? "One bookcase at a time, with row 1 at the top."
        : "Each column is a bookcase, with row 1 at the top. Open a spot to see its spools."
    }</p>
  </div><p class="filament-place-detail-note">${one ? counted(grid.rows, "row", "rows") : counted(grid.columns * grid.rows, "spot", "spots")}</p></header>`;
}

customElements.define("filament-place-spots", SpotsView);

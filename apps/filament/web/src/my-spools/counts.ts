import { html, nothing } from "lit";
import { noFilters, outOfStock, type PlaceGroup, type SpoolFilters } from "../data/spool-filters";
import type { Counts } from "../data/spools";
import { capabilities } from "../host";

export type Change = (next: Partial<SpoolFilters>, replace?: boolean) => void;

type Tile = { key: keyof Counts; label: string; tone?: string; in: PlaceGroup | null; low: boolean };
const spoolsTile: Tile = { key: "spools", label: "Spools", in: null, low: false };
const tiles: readonly Tile[] = [
  spoolsTile,
  { key: "in_printers", label: "In printers", tone: "printing", in: "printers", low: false },
  { key: "drying", label: "In dryers", tone: "drying", in: "dryers", low: false },
  { key: "running_low", label: "Running low", tone: "low", in: null, low: true },
];

export const everySpool: Partial<SpoolFilters> = { in: null, low: false, used: false, ordered: false };
const chosen = (tile: Tile, filters: SpoolFilters) =>
  !outOfStock(filters) && filters.in === tile.in && filters.low === tile.low;
export const showsEverySpool = (filters: SpoolFilters) => chosen(spoolsTile, filters);
const narrowed = (filters: SpoolFilters) =>
  filters.q.trim() !== "" || !!filters.material || !!filters.brand || !!filters.place;

/** These count the whole shelf, and each selection starts over. */
export function countTiles(counts: Counts, filters: SpoolFilters, change: Change) {
  const { printers } = capabilities();
  return html`<div class="spool-counts filament-my-spools-counts">
    ${tiles
      .filter((tile) => printers || tile.in !== "printers")
      .map((tile) => {
        const on = !narrowed(filters) && chosen(tile, filters);
        return html`<button type="button" class="filament-my-spools-count-tile" aria-pressed=${on ? "true" : "false"}
        @click=${() => change(on ? noFilters : { ...noFilters, in: tile.in, low: tile.low })}>
        <span class=${`spool-count-label filament-my-spools-count-label${on ? " on" : ""}`}>
          ${tile.tone ? html`<span class=${`status-dot ${tile.tone} filament-my-spools-dot`} aria-hidden="true"></span>` : nothing}${tile.label}
        </span> <span class="spool-count filament-my-spools-count">${counts[tile.key]}</span>
      </button>`;
      })}
  </div>`;
}

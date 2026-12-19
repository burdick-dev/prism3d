import { type Holding, outOfStock, type SpoolFilters } from "../data/spool-filters";
import type { Counts } from "../data/spools";

export type Change = (next: Partial<SpoolFilters>, replace?: boolean) => void;

type Tile = { key: keyof Counts; label: string; tone?: string; in: Holding | null; low: boolean };

/** Each count, and the spools it filters the list to: Spools is every spool with filament left. */
const tiles: Tile[] = [
  { key: "spools", label: "Spools", in: null, low: false },
  { key: "in_printers", label: "In printers", tone: "printing", in: "printers", low: false },
  { key: "drying", label: "Drying", tone: "drying", in: "drying", low: false },
  { key: "running_low", label: "Running low", tone: "low", in: null, low: true },
];

/** What the Spools chip shows: every spool the search, material and brand let through. */
export const everySpool: Partial<SpoolFilters> = { in: null, low: false, used: false, ordered: false };

/** A tile starts over: no search, material or brand, then its own filter. */
const startOver: Partial<SpoolFilters> = { q: "", material: null, brand: null };

const chosen = (tile: Tile, filters: SpoolFilters) =>
  !outOfStock(filters) && filters.in === tile.in && filters.low === tile.low;

/** Whether the list shows every spool with filament left, as the Spools tile and chip do. */
export const showsEverySpool = (filters: SpoolFilters) => chosen(tiles[0], filters);

/** Whether a search, material or brand narrows the list, which the tiles' counts take no account of. */
const narrowed = (filters: SpoolFilters) => filters.q.trim() !== "" || !!filters.material || !!filters.brand;

/**
 * The counts of every spool you have, each a filter of the list below that clears the search,
 * material and brand first; choosing the chosen one again shows every spool. While a search,
 * material or brand narrows the list, no tile is chosen, since none counts what is shown.
 */
export function CountTiles({ counts, filters, change }: { counts: Counts; filters: SpoolFilters; change: Change }) {
  return (
    <div className="spool-counts">
      {tiles.map((tile) => {
        const on = !narrowed(filters) && chosen(tile, filters);
        return (
          <button
            key={tile.key}
            type="button"
            aria-pressed={on}
            onClick={() =>
              change({
                ...startOver,
                ...(on ? everySpool : { in: tile.in, low: tile.low, used: false, ordered: false }),
              })
            }
          >
            <span className="spool-count-label">
              {tile.tone ? <span className={`status-dot ${tile.tone}`} aria-hidden="true" /> : null}
              {tile.label}
            </span>{" "}
            <span className="spool-count">{counts[tile.key]}</span>
          </button>
        );
      })}
    </div>
  );
}

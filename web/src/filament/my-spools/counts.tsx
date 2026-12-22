import { noFilters, outOfStock, type PlaceGroup, type SpoolFilters } from "../data/spool-filters";
import type { Counts } from "../data/spools";
import { useFilamentCapabilities } from "../host";

export type Change = (next: Partial<SpoolFilters>, replace?: boolean) => void;

type Tile = { key: keyof Counts; label: string; tone?: string; in: PlaceGroup | null; low: boolean };

/** Each count, and the spools it filters the list to: Spools is every spool with filament left. */
const spoolsTile: Tile = { key: "spools", label: "Spools", in: null, low: false };
const tiles: Tile[] = [
  spoolsTile,
  { key: "in_printers", label: "In printers", tone: "printing", in: "printers", low: false },
  { key: "drying", label: "In dryers", tone: "drying", in: "dryers", low: false },
  { key: "running_low", label: "Running low", tone: "low", in: null, low: true },
];

/** The Spools chip keeps the search, material, brand and place. */
export const everySpool: Partial<SpoolFilters> = { in: null, low: false, used: false, ordered: false };

const chosen = (tile: Tile, filters: SpoolFilters) =>
  !outOfStock(filters) && filters.in === tile.in && filters.low === tile.low;

/** Whether the list shows every spool with filament left, as the Spools tile and chip do. */
export const showsEverySpool = (filters: SpoolFilters) => chosen(spoolsTile, filters);

const narrowed = (filters: SpoolFilters) =>
  filters.q.trim() !== "" || !!filters.material || !!filters.brand || !!filters.place;

/**
 * Tiles count the whole inventory, so each starts over and none is selected while narrowed.
 * Choosing the selected tile again shows every spool.
 */
export function CountTiles({ counts, filters, change }: { counts: Counts; filters: SpoolFilters; change: Change }) {
  const { printers } = useFilamentCapabilities();
  return (
    <div className="spool-counts">
      {tiles.map((tile) => {
        if (!printers && tile.in === "printers") return null;
        const on = !narrowed(filters) && chosen(tile, filters);
        return (
          <button
            key={tile.key}
            type="button"
            aria-pressed={on}
            onClick={() => change(on ? noFilters : { ...noFilters, in: tile.in, low: tile.low })}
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

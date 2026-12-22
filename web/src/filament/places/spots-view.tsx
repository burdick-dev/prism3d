import { useState } from "react";
import { Chip } from "../catalog/filters";
import { counted } from "../data/format";
import type { ListedSpool } from "../data/spools";
import { colorKey } from "../data/spools";
import { type Cell, cells, type Grid, noSpot, type SpotKey, spotKey, spotLabel, spotWords } from "../data/spots";
import { Swatch } from "../swatch";

/** The most colors a spot draws. */
const SPOT_SWATCHES = 5;

type Placed = { column: number | null; row: number | null; spool: ListedSpool };

const placed = (spools: ListedSpool[]): Placed[] =>
  spools.map((spool) => ({ column: spool.place?.column ?? null, row: spool.place?.row ?? null, spool }));

/**
 * One spot: its column and row (only the row when one column is shown), its spools' colors and
 * how many; it opens its spools.
 */
function Spot({
  grid,
  cell,
  rowOnly,
  open,
}: {
  grid: Grid;
  cell: Cell<Placed>;
  rowOnly: boolean;
  open: (spot: SpotKey) => void;
}) {
  const label = rowOnly ? `Row ${cell.row}` : spotLabel(grid, cell.column, cell.row);
  if (!cell.spools.length) {
    return (
      <div className="spot-cell empty">
        <span>{label}</span>
        <span>Empty</span>
      </div>
    );
  }
  const colors = new Map(
    cell.spools.flatMap(({ spool }) => (spool.color ? [[colorKey(spool.color), spool.color]] : [])),
  );
  return (
    <button
      type="button"
      className="spot-cell"
      aria-label={`${spotWords(grid, cell.column, cell.row)}: ${counted(cell.spools.length, "spool", "spools")}`}
      onClick={() => open(spotKey(cell.column, cell.row))}
    >
      <span>{label}</span>
      <span className="place-swatches" aria-hidden="true">
        {[...colors.values()].slice(0, SPOT_SWATCHES).map((color) => (
          <Swatch key={colorKey(color)} hex={color.hex} hexes={color.hexes} size={20} />
        ))}
      </span>
      <span>{counted(cell.spools.length, "spool", "spools")}</span>
    </button>
  );
}

/**
 * Columns and rows on One place (Figma: Laptop 237:3003, Phone 237:3622): every spot with its
 * spools' colors, row 1 at the top. On a phone it shows one column at a time.
 */
export function SpotsView({
  name,
  grid,
  spools,
  narrow,
  open,
}: {
  name: string;
  grid: Grid;
  spools: ListedSpool[];
  narrow: boolean;
  open: (spot: SpotKey) => void;
}) {
  const [shown, setShown] = useState(1);
  const one = narrow && grid.columns > 1;
  const column = Math.min(shown, grid.columns);
  const rows = cells(grid, placed(spools));
  const spots = one ? rows.flatMap((row) => row[column - 1] ?? []) : rows.flat();
  const loose = noSpot(placed(spools)).length;
  return (
    <section className="place-card spots-view" aria-labelledby="spots-title">
      <header className="place-head">
        <div>
          <h2 id="spots-title">{one ? `Column ${column}` : "Columns and rows"}</h2>
          <p>
            {one
              ? "One bookcase at a time, with row 1 at the top."
              : "Each column is a bookcase, with row 1 at the top. Open a spot to see its spools."}
          </p>
        </div>
        <p>{one ? counted(grid.rows, "row", "rows") : counted(grid.columns * grid.rows, "spot", "spots")}</p>
      </header>
      {one ? (
        // biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row.
        <div className="spots-columns" role="group" aria-label="Column">
          {Array.from({ length: grid.columns }, (_, index) => index + 1).map((value) => (
            <Chip key={value} on={value === column} onClick={() => setShown(value)}>
              Col {value}
            </Chip>
          ))}
        </div>
      ) : null}
      <div className="spots-grid" style={{ gridTemplateColumns: `repeat(${one ? 1 : grid.columns}, minmax(0, 1fr))` }}>
        {spots.map((cell) => (
          <Spot key={spotKey(cell.column, cell.row)} grid={grid} cell={cell} rowOnly={one} open={open} />
        ))}
      </div>
      {loose ? (
        <button type="button" className="spots-loose" onClick={() => open("none")}>
          <span>No spot yet</span>
          {loose === 1 ? "1 spool is" : `${loose} spools are`} on {name} without a column and row. Open them to set one.
        </button>
      ) : null}
    </section>
  );
}

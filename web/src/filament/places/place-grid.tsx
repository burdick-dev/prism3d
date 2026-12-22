import { type Chip, chipText } from "../data/places";
import { type Cell, cells, type Grid, noSpot, spotLabel, spotWords } from "../data/spots";
import { Link } from "../link";
import { ListedCode } from "../listed-code";
import { Swatch } from "../swatch";

/** A spool on a place card (Figma Spool chip 145:2179); it opens the spool. `detail` replaces its second line. */
export function SpoolChip({ chip, detail }: { chip: Chip; detail?: string }) {
  return (
    <Link className="place-chip" href={`/filament/spools/${chip.code}`}>
      <ChipLabel chip={chip} detail={detail} />
    </Link>
  );
}

export function ChipLabel({ chip, detail }: { chip: Chip; detail?: string | undefined }) {
  const text = chipText(chip);
  return (
    <>
      <Swatch hex={chip.color?.hex ?? null} hexes={chip.color?.hexes} size={24} />
      <span>
        <strong>
          {text.title}
          <ListedCode code={chip.code} />
        </strong>
        <small>{detail ?? text.detail}</small>
      </span>
    </>
  );
}

/** Spools one under another, or two side by side with `pairs`. */
export function Chips({ spools, pairs = false }: { spools: Chip[]; pairs?: boolean }) {
  return (
    <div className={pairs ? "place-chips pairs" : "place-chips"}>
      {spools.map((chip) => (
        <SpoolChip key={chip.id} chip={chip} />
      ))}
    </div>
  );
}

/** One spot: its column and row, and its spools, or Empty. */
function Spot({ grid, cell }: { grid: Grid; cell: Cell<Chip> }) {
  return (
    <section className="place-spot" aria-label={spotWords(grid, cell.column, cell.row)}>
      <h4 className="place-spot-label">{spotLabel(grid, cell.column, cell.row)}</h4>
      {cell.spools.length ? (
        <Chips spools={cell.spools} pairs={grid.columns === 1} />
      ) : (
        <p className="place-empty">Empty</p>
      )}
    </section>
  );
}

/**
 * A shelf or cabinet drawn as it stands (Figma 230:2426): columns side by side, row 1 at the top,
 * then the spools with no spot yet.
 */
export function PlaceGrid({ grid, spools }: { grid: Grid; spools: Chip[] }) {
  const rows = cells(grid, spools);
  const loose = noSpot(spools);
  return (
    <>
      <div className="place-grid" style={{ gridTemplateColumns: `repeat(${grid.columns}, minmax(0, 1fr))` }}>
        {rows.flat().map((cell) => (
          <Spot key={`${cell.column}-${cell.row}`} grid={grid} cell={cell} />
        ))}
      </div>
      {loose.length ? (
        <section className="place-spot" aria-label="No spot yet">
          <h4 className="place-loose">No spot yet</h4>
          <Chips spools={loose} pairs />
        </section>
      ) : null}
    </>
  );
}

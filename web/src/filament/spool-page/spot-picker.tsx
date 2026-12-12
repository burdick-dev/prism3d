import { Chip } from "../catalog/filters";
import type { Grid } from "../data/spots";

/** Numbers 1 to `count` as chips; choosing the chosen one again clears it. */
function Numbers({
  label,
  count,
  chosen,
  onChoose,
}: {
  label: string;
  count: number;
  chosen: number | null;
  onChoose: (value: number | null) => void;
}) {
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row.
    <div className="move-spot-numbers" role="group" aria-label={label}>
      <span>{label}</span>
      {Array.from({ length: count }, (_, index) => index + 1).map((value) => (
        <Chip key={value} on={chosen === value} onClick={() => onChoose(chosen === value ? null : value)}>
          {value}
        </Chip>
      ))}
    </div>
  );
}

/**
 * The spot in a shelf or cabinet a move puts the spool (Figma 237:4004): a column, unless the place
 * has only one, and a row. Leaving them unchosen puts it there with no spot yet.
 */
export function SpotPicker({
  name,
  grid,
  column,
  row,
  note,
  onColumn,
  onRow,
}: {
  name: string;
  grid: Grid;
  column: number | null;
  row: number | null;
  note: string | null;
  onColumn: (column: number | null) => void;
  onRow: (row: number | null) => void;
}) {
  return (
    <section className="move-spot" aria-label={`Spot in ${name}`}>
      <h3>Spot in {name}</h3>
      {grid.columns > 1 ? <Numbers label="Column" count={grid.columns} chosen={column} onChoose={onColumn} /> : null}
      <Numbers label="Row" count={grid.rows} chosen={row} onChoose={onRow} />
      {note ? <p>{note}</p> : null}
    </section>
  );
}

import { useState } from "react";
import { counted } from "../data/format";
import { filamentRows } from "../data/places";
import type { Group } from "../data/spools";
import { colorKey } from "../data/spools";
import { Swatch } from "../swatch";

/** How many filaments One place lists before Show all. */
const FIRST_ROWS = 8;

/** By filament on One place (Figma 149:2422): one row per filament with its colors; a row opens its spools. */
export function ByFilament({
  groups,
  total,
  open,
}: {
  groups: Group[];
  total: number;
  open: (filament: string) => void;
}) {
  const [everything, setEverything] = useState(false);
  const rows = filamentRows(groups);
  const shown = everything ? rows : rows.slice(0, FIRST_ROWS);
  const spools = shown.reduce((sum, row) => sum + row.spools, 0);
  return (
    <section className="place-card by-filament" aria-labelledby="by-filament">
      <header className="place-head">
        <div>
          <h2 id="by-filament">By filament</h2>
          <p>One row per filament with its colors. Open a row to see its spools.</p>
        </div>
        <p>{counted(rows.length, "filament", "filaments")}</p>
      </header>
      <ul>
        {shown.map((row) => (
          <li key={row.key}>
            <button type="button" onClick={() => open(row.key)}>
              <span className="place-swatches" aria-hidden="true">
                {row.colors.slice(0, 5).map((color) => (
                  <Swatch key={colorKey(color)} hex={color.hex} hexes={color.hexes} size={20} />
                ))}
                {row.colors.length > 5 ? <small>+{row.colors.length - 5}</small> : null}
              </span>
              <span className="by-filament-name">
                <strong>{row.name}</strong>
                <small>{row.detail}</small>
              </span>
              {row.low ? <span className="by-filament-low">{row.low} low</span> : null}
              <span aria-hidden="true">›</span>
            </button>
          </li>
        ))}
      </ul>
      {rows.length > shown.length ? (
        <footer>
          <p>
            Showing {shown.length} of {rows.length} filaments · {spools} of {total} spools
          </p>
          <button type="button" className="text-link" onClick={() => setEverything(true)}>
            Show all →
          </button>
        </footer>
      ) : null}
    </section>
  );
}

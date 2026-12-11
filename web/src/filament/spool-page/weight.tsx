import { fullness, grams, metres, thousands } from "../data/format";
import type { Spool } from "../data/spools";
import { Meter } from "../meter";

type Tile = { label: string; value: string; sub?: string };

/** How much is left, and what that weight is made of. */
export function Weight({ spool, narrow }: { spool: Spool; narrow: boolean }) {
  const left = spool.remaining_grams;
  const percent = Math.round(fullness(left, spool.starting_grams) * 100);
  const tiles = weightTiles(spool, narrow);
  return (
    <section className="spool-panel" aria-labelledby="weight-title">
      <header>
        <h2 id="weight-title">Weight</h2>
        {narrow ? null : <p>Running low below 25%</p>}
      </header>
      <p className="spool-reading">
        <strong>{grams(left)}</strong> left of {grams(spool.starting_grams)} · {percent}%
      </p>
      <Meter remaining={left} starting={spool.starting_grams} low={spool.running_low} />
      <dl className="spool-tiles">
        {tiles.map((tile) => (
          <div key={tile.label}>
            <dt>{tile.label}</dt>
            <dd>{tile.value}</dd>
            {tile.sub ? <dd className="sub">{tile.sub}</dd> : null}
          </div>
        ))}
      </dl>
    </section>
  );
}

const holders = { spool: "its own spool", cardboard: "cardboard spool", refill: "a refill has none" };

function weightTiles(spool: Spool, narrow: boolean): Tile[] {
  const used = Math.max(0, spool.starting_grams - spool.remaining_grams);
  const empty: Tile = {
    label: "Empty spool",
    value: spool.own_spool_grams === null ? "—" : grams(spool.own_spool_grams),
    sub: holders[spool.bought_as],
  };
  const tiles: Tile[] = [empty, { label: "Used", value: grams(used) }, lengthTile(spool, narrow)];
  return narrow ? tiles : [{ label: "Net when new", value: grams(spool.starting_grams) }, ...tiles];
}

function lengthTile(spool: Spool, narrow: boolean): Tile {
  const density = spool.filament?.density ?? null;
  const diameter = spool.filament?.diameters[0] ?? 1.75;
  const length = metres(spool.remaining_grams, density, diameter);
  return {
    label: narrow ? "Length" : "Length left",
    value: length === null ? "—" : `${thousands(Math.round(length))} m`,
    sub: narrow ? "left" : density ? `${density} g/cm³` : "density not known",
  };
}

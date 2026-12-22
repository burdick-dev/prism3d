import { useAccess } from "../../access";
import { LitSpool } from "../../lit-slice/spool";
import { grams, meters, thousands } from "../data/format";
import type { Spool } from "../data/spools";
import { Meter } from "../meter";
import { HolderRow, WeighRow } from "./weigh";

type Tile = { label: string; value: string; sub?: string };

/**
 * How much is left, what that weight is made of, and updating it (#123 step 5.3). A used up
 * spool's card only reads.
 */
export function Weight({
  spool,
  narrow,
  onChanged,
  onMove,
}: {
  spool: Spool;
  narrow: boolean;
  onChanged: (spool: Spool) => void;
  onMove: () => void;
}) {
  const archived = spool.archived_at !== null;
  const editable = useAccess().role !== "guest" && !archived;
  const left = spool.remaining_grams;
  const tiles = weightTiles(spool, narrow);
  return (
    <section className="spool-panel" aria-labelledby="weight-title">
      <header>
        <h2 id="weight-title">Weight</h2>
        {narrow ? null : <p>Running low below 25%</p>}
      </header>
      <LitSpool
        code={spool.code}
        snapshot={{
          code: spool.code,
          color: spool.color?.name ?? null,
          grams: left,
          startingGrams: spool.starting_grams,
          archived,
        }}
      />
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
      {narrow ? null : <HolderRow spool={spool} onMove={editable ? onMove : undefined} />}
      {editable && <WeighRow spool={spool} narrow={narrow} onChanged={onChanged} />}
    </section>
  );
}

function weightTiles(spool: Spool, narrow: boolean): Tile[] {
  const used = Math.max(0, spool.starting_grams - spool.remaining_grams);
  const holder = spool.holder;
  const empty: Tile = {
    label: "Empty spool",
    value: holder ? grams(holder.empty_grams) : "—",
    sub: holder
      ? holder.kind === "own"
        ? "its own spool"
        : holder.name
      : spool.bought_as === "refill"
        ? "no holder yet"
        : "not known",
  };
  const tiles: Tile[] = [empty, { label: "Used", value: grams(used) }, lengthTile(spool, narrow)];
  return narrow ? tiles : [{ label: "Net when new", value: grams(spool.starting_grams) }, ...tiles];
}

function lengthTile(spool: Spool, narrow: boolean): Tile {
  const density = spool.filament?.density ?? null;
  const diameter = spool.filament?.diameters[0] ?? 1.75;
  const length = meters(spool.remaining_grams, density, diameter);
  return {
    label: narrow ? "Length" : "Length left",
    value: length === null ? "—" : `${thousands(Math.round(length))} m`,
    sub: narrow ? "left" : density ? `${density} g/cm³` : "density not known",
  };
}

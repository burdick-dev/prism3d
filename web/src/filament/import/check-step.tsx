import { useState } from "react";
import { counted } from "../data/format";
import type { Draft, ImportSource, Preview } from "../data/import";
import { Link } from "../link";
import { Duplicates } from "./duplicates";

/** What comes over, by what the file calls it; some only from one app's files. */
const comesOver: { from: string; to: string; only?: ImportSource }[] = [
  {
    from: "Spool type",
    to: "Bought as: Plastic and Cardboard come in as a spool, Refill as a refill",
    only: "filament_profiles",
  },
  { from: "Empty spool weight", to: "The holder’s empty weight" },
  {
    from: "Price, currency, purchase date and link",
    to: "Details. The link’s site becomes the seller; the link and purchase notes go into Notes.",
  },
  { from: "TD, nozzle, bed", to: "Print settings for that spool" },
  {
    from: "Last dried, flow ratio, pressure advance and anything else",
    to: "Added to the spool’s Notes, one line per field",
  },
];

/** Step 4, Check and import (Figma 292:3842): the counts, spools already here, and what comes over. */
export function CheckStep({
  preview,
  draft,
  change,
}: {
  preview: Preview;
  draft: Draft;
  change: (next: Partial<Draft>) => void;
}) {
  const { summary } = preview;
  const places = preview.places.locations.filter((location) => location.kind !== "on_printer").length;
  const tiles = [
    {
      label: "Matched to the catalog",
      count: summary.matched_filaments,
      detail: counted(summary.matched_spools, "spool", "spools"),
    },
    {
      label: "Filaments to match",
      count: summary.to_match_filaments,
      detail: counted(summary.to_match_spools, "spool", "spools"),
    },
    {
      label: "Places",
      count: places,
      detail: `${summary.places_to_check} to check · ${summary.places_to_create} to create`,
    },
    {
      label: "Already here",
      count: summary.already_here,
      detail: `${summary.already_here === 1 ? "spool" : "spools"} · skipped`,
    },
  ];
  return (
    <>
      <dl className="import-tiles">
        {tiles.map((tile) => (
          <div key={tile.label}>
            <dt>{tile.label}</dt>
            <dd>{tile.count}</dd>
            <dd>{tile.detail}</dd>
          </div>
        ))}
      </dl>
      {preview.already_here.length > 0 ? <AlreadyHere preview={preview} /> : null}
      {preview.likely_duplicates.length > 0 ? <Duplicates preview={preview} draft={draft} change={change} /> : null}
      <section className="import-card" aria-labelledby="import-over">
        <h2 id="import-over">What comes over</h2>
        <dl className="import-over">
          {comesOver
            .filter((row) => !row.only || row.only === preview.file.source)
            .map((row) => (
              <div key={row.from}>
                <dt>{row.from}</dt>
                <dd>{row.to}</dd>
              </div>
            ))}
        </dl>
      </section>
    </>
  );
}

function AlreadyHere({ preview }: { preview: Preview }) {
  const [open, setOpen] = useState(false);
  const here = preview.already_here;
  const spools = counted(here.length, "spool", "spools");
  const imported = here.every((spool) => spool.reason === "imported");
  const one = here.length === 1;
  const these = one ? "This spool" : `These ${spools}`;
  const why = imported ? "came in on an earlier import" : `${one ? "is" : "are"} already in your spools`;
  const they = one ? "it is" : "they are";
  return (
    <section className="import-card import-here" aria-labelledby="import-here">
      <div className="import-card-title">
        <h2 id="import-here">Already here</h2>
        <small>{spools} · skipped</small>
      </div>
      <div className="import-foot">
        <p>{`${these} ${why}, so ${they} left as ${they}.`}</p>
        {open ? null : (
          <button type="button" className="import-link" onClick={() => setOpen(true)}>
            Show the {here.length} →
          </button>
        )}
      </div>
      {open ? (
        <ul className="import-here-list">
          {here.map((spool) => (
            <li key={spool.source_id}>
              {spool.source_id} is <Link href={`/filament/spools/${spool.number}`}>#{spool.number}</Link>
              {spool.reason === "tag" ? ", by its tag" : ""}
            </li>
          ))}
        </ul>
      ) : null}
    </section>
  );
}

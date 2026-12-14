import { useState } from "react";
import { counted } from "../data/format";
import type { Draft, ImportSource, Preview } from "../data/import";
import { tiles } from "../data/import-tally";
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

/** The rows of What comes over for files from `source`. */
const comingOver = (source: ImportSource) => comesOver.filter((row) => !row.only || row.only === source);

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
  return (
    <>
      <dl className="import-tiles">
        {tiles(preview, draft).map((tile) => (
          <div key={tile.label}>
            <dt>{tile.label}</dt>
            <dd>{tile.count}</dd>
            <dd>{tile.detail}</dd>
          </div>
        ))}
      </dl>
      {preview.already_here.length > 0 ? <AlreadyHere here={preview.already_here} /> : null}
      {preview.likely_duplicates.length > 0 ? <Duplicates preview={preview} draft={draft} change={change} /> : null}
      <section className="import-card" aria-labelledby="import-over">
        <h2 id="import-over">What comes over</h2>
        <dl className="import-over">
          {comingOver(preview.file.source).map((row) => (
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

type Here = Preview["already_here"];

const are = (one: boolean) => (one ? "is" : "are");

/** "These 2 spools came in on an earlier import, so they are left as they are." */
function hereWords(here: Here): string {
  const one = here.length === 1;
  const these = one ? "This spool" : `These ${counted(here.length, "spool", "spools")}`;
  const imported = here.every((spool) => spool.reason === "imported");
  const why = imported ? "came in on an earlier import" : `${are(one)} already in your spools`;
  const they = one ? "it is" : "they are";
  return `${these} ${why}, so ${they} left as ${they}.`;
}

function AlreadyHere({ here }: { here: Here }) {
  const [open, setOpen] = useState(false);
  return (
    <section className="import-card import-here" aria-labelledby="import-here">
      <div className="import-card-title">
        <h2 id="import-here">Already here</h2>
        <small>{counted(here.length, "spool", "spools")} · skipped</small>
      </div>
      <div className="import-foot">
        <p>{hereWords(here)}</p>
        {open ? null : (
          <button type="button" className="import-link" onClick={() => setOpen(true)}>
            Show the {here.length} →
          </button>
        )}
      </div>
      {open ? <HereList here={here} /> : null}
    </section>
  );
}

function HereList({ here }: { here: Here }) {
  return (
    <ul className="import-here-list">
      {here.map((spool) => (
        <li key={spool.source_id}>
          {spool.source_id} is <Link href={`/filament/spools/${spool.number}`}>#{spool.number}</Link>
          {spool.reason === "tag" ? ", by its tag" : ""}
        </li>
      ))}
    </ul>
  );
}

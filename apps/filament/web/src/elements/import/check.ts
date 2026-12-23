import { html, nothing } from "lit";
import { counted } from "../../data/format";
import type { Draft, ImportSource, Preview } from "../../data/import";
import { tiles } from "../../data/import-tally";
import { link } from "../../link";
import type { Change } from "./controls";
import { duplicates } from "./duplicates";

const comesOver: readonly { from: string; to: string; only?: ImportSource }[] = [
  {
    from: "Spool type",
    to: "Purchased as: Plastic and Cardboard come in as a spool, Refill as a refill",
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

export function checkStep(
  preview: Preview,
  draft: Draft,
  change: Change,
  showHere: () => void,
  open: boolean,
  id: string,
) {
  return html`
    <dl class="filament-import-tiles">
      ${tiles(preview, draft).map(
        (tile) => html`<div class="filament-import-tile">
        <dt class="filament-import-detail">${tile.label}</dt>
        <dd class="filament-import-tile-count">${tile.count}</dd>
        <dd class="filament-import-tile-detail filament-import-detail">${tile.detail}</dd>
      </div>`,
      )}
    </dl>
    ${preview.already_here.length ? alreadyHere(preview.already_here, showHere, open, id) : nothing}
    ${duplicates(preview, draft, change, id)}
    <section class="filament-import-card" aria-labelledby=${`${id}-over`}>
      <h2 class="filament-import-card-heading" id=${`${id}-over`}>What comes over</h2>
      <dl class="filament-import-over">
        ${comesOver
          .filter((row) => !row.only || row.only === preview.file.source)
          .map(
            (row) => html`
          <div class="filament-import-term filament-import-over-row">
            <dt class="filament-import-term-name filament-import-over-name">${row.from}</dt>
            <dd class="filament-import-term-detail">${row.to}</dd>
          </div>`,
          )}
      </dl>
    </section>`;
}

type Here = Preview["already_here"];

function hereWords(here: Here) {
  const one = here.length === 1;
  const these = one ? "This spool" : `These ${counted(here.length, "spool", "spools")}`;
  const why = here.every((spool) => spool.reason === "imported")
    ? "came in on an earlier import"
    : `${one ? "is" : "are"} already in your spools`;
  const they = one ? "it is" : "they are";
  return `${these} ${why}, so ${they} left as ${they}.`;
}

function alreadyHere(here: Here, show: () => void, open: boolean, id: string) {
  return html`
    <section class="filament-import-card filament-import-here" aria-labelledby=${`${id}-here`}>
      <div class="filament-import-card-title">
        <h2 class="filament-import-card-heading" id=${`${id}-here`}>Already here</h2>
        <small class="filament-import-detail">${counted(here.length, "spool", "spools")} · skipped</small>
      </div>
      <div class="filament-import-foot">
        <p class="filament-import-lead">${hereWords(here)}</p>
        ${
          open
            ? nothing
            : html`
          <button type="button" class="filament-import-link" @click=${show}>Show the ${here.length} →</button>`
        }
      </div>
      ${
        open
          ? html`
        <ul class="filament-import-here-list">${here.map(
          ({ code, reason, source_id: sourceId }) => html`
          <li>${sourceId} is ${link(`/filament/spools/${encodeURIComponent(code)}`, `spool ${code}`, {
            className: "filament-import-here-link",
          })}${reason === "tag" ? ", by its tag" : ""}</li>`,
        )}</ul>`
          : nothing
      }
    </section>`;
}

import { html, nothing } from "lit";
import { shortDay } from "../data/drying";
import { day, money, weight } from "../data/format";
import { whereLines } from "../data/places";
import type { Spool } from "../data/spools";
import { taskProblem } from "./markup";
import type { Task } from "./task";

export const boughtAs = { spool: "Spool", cardboard: "Cardboard spool", refill: "Refill" };

export function locationCard(
  spool: Spool,
  printers: boolean,
  editable: boolean,
  task: Task,
  onMove: () => void,
  onReturn: () => void,
) {
  const where = whereLines(spool, printers);
  return html`<section class="spool-panel filament-spool-detail-panel" aria-label="Where it is">
    <h2 class="filament-spool-detail-panel-title">Where it is</h2>
    <p class="spool-where filament-spool-detail-strong">${where.line}</p>
    ${where.explain ? html`<p class="spool-note filament-spool-detail-note">${where.explain}</p>` : nothing}
    ${taskProblem(task)}
    ${
      editable && !spool.archived_at
        ? html`<div class="spool-where-actions filament-spool-detail-where-actions">
      <button type="button" class="pill secondary filament-spool-detail-pill" ?disabled=${task.busy} @click=${onMove}>Move</button>
      ${
        where.home
          ? html`<button type="button" class="pill secondary filament-spool-detail-pill" ?disabled=${task.busy}
        @click=${onReturn}>Return to its home</button>`
          : nothing
      }
    </div>`
        : nothing
    }
  </section>`;
}

type Row = readonly [label: string, value: string | null];

export function purchaseCard(spool: Spool, onEdit: () => void) {
  if (!spool.bought_as) return nothing;
  const { price, currency, starting_grams: starting } = spool;
  const purchase: Row[] = [
    ["Price", price !== null && currency !== null ? money(Number(price), currency) : null],
    ["Purchased on", spool.bought_on ? day(spool.bought_on) : null],
    ["Purchased from", spool.seller],
    ["Purchase order number", spool.order_number],
    ["Amount purchased", starting > 0 ? weight(starting) : null],
    [
      "Cost per kg",
      price !== null && currency !== null && starting > 0 ? money((Number(price) * 1000) / starting, currency) : null,
    ],
    ["Purchased as", boughtAs[spool.bought_as]],
  ];
  const dried = spool.drying[0]?.started_at;
  const use: Row[] = [
    ["Lot", spool.lot],
    ["Last dried", dried ? `${shortDay(dried)}, ${new Date(dried).getFullYear()}` : null],
  ];
  return html`<section class="spool-panel filament-spool-detail-panel" aria-label="Purchase details">
    <header class="filament-spool-detail-panel-header"><h2 class="filament-spool-detail-panel-title">Purchase details</h2>
      <button type="button" class="text-link filament-spool-detail-text-link" @click=${onEdit}>Edit</button></header>
    ${rows(purchase)}
    ${use.some(([, value]) => value !== null) ? rows(use, true) : nothing}
    ${
      spool.notes
        ? html`<div class="spool-notes filament-spool-detail-notes filament-spool-detail-rule">
      <h3 class="filament-spool-detail-row-key">Notes</h3><p>${spool.notes}</p></div>`
        : nothing
    }
  </section>`;
}

function rows(values: readonly Row[], divided = false) {
  return html`<dl class="spool-rows filament-spool-detail-rows ${divided ? "filament-spool-detail-rule" : ""}">
    ${values.map(([label, value]) =>
      value === null
        ? nothing
        : html`<div class="filament-spool-detail-row">
      <dt class="filament-spool-detail-row-key">${label}</dt><dd class="filament-spool-detail-row-value">${value}</dd></div>`,
    )}
  </dl>`;
}

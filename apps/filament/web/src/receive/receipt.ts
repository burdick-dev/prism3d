import { html, nothing } from "lit";
import { counted, day } from "../data/format";
import type { OnOrderSpool } from "../data/on-order";
import { MY_SPOOLS } from "../data/remembered-search";
import { withPrinters } from "../frame";
import { link } from "../link";
import { banner } from "../ui";
import { labelLink } from "./label-link";

const spoolsWord = (spools: readonly OnOrderSpool[]) =>
  spools.length === 1 && spools[0] ? spools[0].code : counted(spools.length, "spool", "spools");

function purchase(spool: OnOrderSpool | undefined, title: string) {
  if (!spool) return nothing;
  const fields = [
    ["Purchased from", spool.seller],
    ["Order number", spool.order_number],
    ["Bought on", spool.bought_on && day(spool.bought_on)],
    ["Currency", spool.currency],
  ];
  return html`<aside class="filament-receive-card" aria-label=${title}>
    <h2 class="filament-receive-title">${title}</h2>
    <dl class="filament-receive-fields">${fields.map(([name, value]) =>
      value
        ? html`<div class="filament-receive-field"><dt class="filament-receive-field-name">${name}</dt>
        <dd class="filament-receive-field-value">${value}</dd></div>`
        : nothing,
    )}</dl>
  </aside>`;
}

type Confirmation = {
  spools: readonly OnOrderSpool[];
  place: string;
  busy: boolean;
  error: string | null;
  onReceive: (labels: boolean) => void;
  onChange: () => void;
  cancel: () => void;
};

export function confirmReceipt({ spools, place, busy, error, onReceive, onChange, cancel }: Confirmation) {
  const title = `Receive ${spoolsWord(spools)}`;
  const unknown = spools.some((spool) => spool.to_choose);
  return html`<div class="filament-receive-columns">
    <section class="filament-receive-card" aria-label=${title}>
      <h2 class="filament-receive-title">${title}</h2>
      <p>${place}</p>
      <p class="filament-receive-note">
        ${`Confirming moves ${spools.length === 1 ? "this roll" : "these rolls"} into stock.`}${
          unknown ? withPrinters(" If its filament is unknown, AMS still skips it.") : nothing
        }
      </p>
      ${error ? banner(error, "receive-refused") : nothing}
      <div class="filament-receive-actions">
        <button type="button" class="pill secondary filament-inventory-pill filament-receive-action" ?disabled=${busy} @click=${() => onReceive(false)}>Without labels</button>
        <button type="button" class="pill secondary filament-inventory-pill filament-receive-action" ?disabled=${busy} @click=${() => onReceive(true)}>With labels</button>
      </div>
      <div class="filament-receive-actions">
        <button type="button" class="filament-receive-text-link" ?disabled=${busy} @click=${onChange}>Change place</button>
        <button type="button" class="filament-receive-text-link" ?disabled=${busy} @click=${cancel}>Cancel</button>
      </div>
    </section>
    ${purchase(spools[0], "Purchase details")}
  </div>`;
}

function waitingNote(word: string, received: number, waiting: number): string {
  const only = `Only ${word} ${received === 1 ? "was" : "were"} received.`;
  if (waiting === 1) return `${only} 1 other roll on this order stays out of stock until you receive it.`;
  return `${only} ${waiting} other rolls on this order stay out of stock until you receive them.`;
}

function chooseLink(spools: readonly OnOrderSpool[]) {
  const [spool] = spools;
  if (spools.length !== 1 || !spool?.to_choose) return nothing;
  return link(`/filament/spools/${spool.code}?choose`, "Choose filament", {
    className: "pill secondary filament-receive-action",
  });
}

export type Receipt = { spools: readonly OnOrderSpool[]; place: string; waiting: number; labels: boolean };

export function received({ spools, place, waiting, labels }: Receipt) {
  const word = spoolsWord(spools);
  const title = `${word} ${spools.length === 1 ? "is" : "are"} now in stock`;
  return html`<div class="filament-receive-columns">
    <section class="filament-receive-card" aria-label=${title}>
      <h2 class="filament-receive-title">${title}</h2>
      <p>${place}</p>
      ${waiting > 0 ? html`<p class="filament-receive-note">${waitingNote(word, spools.length, waiting)}</p>` : nothing}
      ${labels ? html`<ul class="filament-receive-labels">${spools.map((spool) => html`<li>${labelLink(spool.code)}</li>`)}</ul>` : nothing}
      <div class="filament-receive-actions">
        ${link(MY_SPOOLS, "View My spools", { className: "pill primary filament-receive-action" })}
        ${chooseLink(spools)}
      </div>
    </section>
    ${purchase(spools[0], "Purchase")}
  </div>`;
}

const orderOf = (spool: OnOrderSpool) => `${spool.seller ?? ""}\u0000${spool.order_number ?? ""}`;

/** Count the other spools on the same orders, not merely others from the same seller. */
export function waitingOf(all: readonly OnOrderSpool[], spools: readonly OnOrderSpool[]): number {
  const orders = new Set(spools.filter((spool) => spool.order_number).map(orderOf));
  const codes = new Set(spools.map((spool) => spool.code));
  return all.filter((spool) => orders.has(orderOf(spool)) && !codes.has(spool.code)).length;
}

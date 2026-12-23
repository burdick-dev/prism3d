import { html, nothing } from "lit";
import { counted } from "../data/format";
import { type OnOrderSpool, orderedName, orderLine, receiveHref } from "../data/on-order";
import { listFiltered, type SpoolFilters } from "../data/spool-filters";
import { stockChange, withPrinters } from "../frame";
import { link } from "../link";
import { swatch } from "../swatch";
import { banner } from "../ui";
import { spoolTitle } from "./group";
import { loadingSpools } from "./used-up";

type Selection = {
  selected: string[] | null;
  select: (next: string[] | null) => void;
};

type OnOrder = {
  spools: OnOrderSpool[] | null;
  error: string | null;
  filters: SpoolFilters;
  id: string;
  selection: Selection;
};

export function onOrder({ spools: all, error, filters, id, selection }: OnOrder) {
  const warning = error
    ? banner(all ? `${error} The list shown may be out of date.` : error, "on_order_unread")
    : nothing;
  if (!all) return error ? warning : loadingSpools();
  const spools = listFiltered(all, filters);
  return html`${warning}<section class="on-order filament-my-spools-past-stock" aria-labelledby=${id}>
    <header class="filament-my-spools-past-head">
      <h2 id=${id} class="filament-my-spools-past-title">On order</h2>
      <p class="filament-my-spools-spool-note">Awaiting delivery <strong class="filament-my-spools-order-count">${all.length}</strong></p>
    </header>
    ${empty(all.length, spools.length)}
    <ul class="filament-my-spools-past-list">${spools.map((spool) => orderedRow(spool, selection))}</ul>
    ${stockChange(selecting(spools.length, selection))}
    <p class="on-order-note filament-my-spools-spool-note">Not in stock: no place is assigned. Spools on order are not
      ${withPrinters("matched to an AMS, ")}used or dried until you receive them.</p>
  </section>`;
}

function empty(total: number, shown: number) {
  if (!total) return html`<p class="quiet">No spool is on order.</p>`;
  return shown ? nothing : html`<p class="quiet">No spool matches. Try another search.</p>`;
}

function orderedRow(spool: OnOrderSpool, { selected, select }: Selection) {
  const name = orderedName(spool);
  const toggle = () =>
    select(
      selected?.includes(spool.code)
        ? selected.filter((code) => code !== spool.code)
        : [...(selected ?? []), spool.code],
    );
  const receive = receiveHref([spool.code]);
  return html`<li class="filament-my-spools-order-row">
    ${
      selected
        ? html`<input type="checkbox" class="filament-my-spools-order-control" aria-label=${`Select ${spool.code}, ${name}`}
      .checked=${selected.includes(spool.code)} @change=${toggle}>`
        : nothing
    }
    ${swatch({ hex: spool.color?.hex ?? null, hexes: spool.color?.hexes, size: 36 })}
    <div class="spool-name filament-my-spools-spool-name">
      ${spoolTitle(name, spool.code, "filament-my-spools", false)}
      <p class="filament-my-spools-spool-meta">${[spool.code, orderLine(spool), "Awaiting delivery"].filter(Boolean).join(" · ")}</p>
    </div>
    ${
      selected
        ? nothing
        : stockChange(
            link(receive, "Receive", {
              className: "pill secondary filament-my-spools-order-control",
              label: `Receive ${spool.code}`,
            }),
          )
    }
  </li>`;
}

function selecting(visible: number, { selected, select }: Selection) {
  if (!selected) {
    return visible < 2
      ? nothing
      : html`<div class="on-order-actions filament-my-spools-order-actions">
      <button type="button" class="pill primary" @click=${() => select([])}>Select spools to receive</button>
    </div>`;
  }
  return html`<div class="on-order-actions filament-my-spools-order-actions">
    ${
      selected.length
        ? link(receiveHref(selected), `Receive ${counted(selected.length, "spool", "spools")}`, {
            className: "pill primary",
          })
        : html`<span class="quiet">Select the spools that arrived.</span>`
    }
    <button type="button" class="pill secondary" @click=${() => select(null)}>Cancel</button>
  </div>`;
}

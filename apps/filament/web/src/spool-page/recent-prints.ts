import { html, nothing } from "lit";
import { printGrams, printName, printSubtitle } from "../data/prints";
import type { Spool } from "../data/spools";

export function recentPrints(spool: Spool, narrow: boolean) {
  if (!spool.prints.length) return nothing;
  return html`<section class="spool-panel spool-list spool-prints filament-spool-detail-panel" aria-label="Recent prints">
    <header class="filament-spool-detail-panel-header"><h2 class="filament-spool-detail-panel-title">Recent prints</h2></header>
    <ul class="filament-spool-detail-list">${spool.prints.slice(0, narrow ? 3 : undefined).map((print) => {
      const grams = printGrams(print, narrow);
      return html`<li class="filament-spool-detail-list-row">
        <span class="filament-spool-detail-list-text"><strong class="filament-spool-detail-strong">${printName(print)}</strong>
          <small class="filament-spool-detail-list-note">${printSubtitle(print, narrow)}</small></span>
        <span class="print-grams filament-spool-detail-print-grams ${grams.measured ? "" : "unmeasured"}">${grams.text}</span></li>`;
    })}</ul>
  </section>`;
}

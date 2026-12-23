import { html, nothing } from "lit";
import { catalogAddress } from "../data/remembered-search";
import { link } from "../link";
import { banner } from "../ui";

export function missingDetail(record: "Color" | "Filament", missing: boolean, error: string | null) {
  const scope = `filament-${record.toLowerCase()}-detail`;
  return html`
    ${link(catalogAddress(), "← Catalog", { className: `back ${scope}-back` })}
    ${error ? banner(error, "catalog_unread") : nothing}
    ${
      missing
        ? html`<div class="empty">
      <h1 class=${`${scope}-page-title`} tabindex="-1">${record} not found</h1>
      <p>The catalog has no ${record.toLowerCase()} at this address.</p>
    </div>`
        : nothing
    }
    ${!missing && !error ? html`<p class="quiet" role="status" aria-live="polite">Loading…</p>` : nothing}`;
}

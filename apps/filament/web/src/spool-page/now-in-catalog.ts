import { html } from "lit";

type SuggestionStrip = { title: string; detail: string; onReview: () => void; scope?: string };

export function nowInCatalog({ title, detail, onReview, scope = "filament-spool-detail" }: SuggestionStrip) {
  return html`<section class="now-in-catalog ${scope}-now-in-catalog" aria-label=${title}>
    <div class=${`${scope}-holder-text`}><p class="now-in-catalog-title ${scope}-now-in-catalog-title">${title}</p>
      <p class="spool-note ${scope}-note">${detail}</p></div>
    <button type="button" class="pill secondary ${scope}-pill" @click=${onReview}>Review and link</button>
  </section>`;
}

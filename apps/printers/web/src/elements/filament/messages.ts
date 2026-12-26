import { html, nothing } from "lit";
import { levelLabel, type PrinterError } from "../../fleet-data/errors";

export function caution(error: PrinterError, location: "slot" | "unit") {
  return html`<span class=${`printers-filament-caution ${error.level} ${location}`}>
    <span aria-hidden="true">!</span>
    <span class="printers-filament-sr">${levelLabel[error.level]}: ${error.title}</span>
  </span>`;
}

export function placeMessage(error: PrinterError, location: "slot" | "unit") {
  return html`<section class=${`printers-filament-place-message ${error.level} ${location}`} aria-label=${error.title}>
    <p class="printers-filament-place-title">
      <i class="printers-filament-place-dot" aria-hidden="true"></i>
      <strong class="printers-filament-place-name">${error.title}</strong>
      <span class="printers-filament-place-level">${levelLabel[error.level]}</span>
    </p>
    <p class="printers-filament-place-copy">${error.detail}</p>
    ${error.said ? html`<p class="printers-filament-place-copy">${error.said}</p>` : nothing}
    ${error.code ? errorCode(error) : nothing}
  </section>`;
}

function errorCode({ code, link, link_label }: PrinterError) {
  if (!link || !/^https?:\/\//i.test(link)) return html`<p class="printers-filament-place-copy">${code}</p>`;
  return html`<p class="printers-filament-place-copy">
    ${link_label ? html`<span>${code}</span> · ` : nothing}
    <a class="external-link" href=${link} target="_blank" rel="noreferrer">${link_label ?? code}<span aria-hidden="true"> ↗</span
      ><span class="printers-filament-sr"> (opens the maker's page)</span></a>
  </p>`;
}

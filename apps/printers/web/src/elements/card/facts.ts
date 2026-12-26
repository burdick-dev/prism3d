import { html, nothing, svg } from "lit";
import { repeat } from "lit/directives/repeat.js";
import { type Details, facts, type PassiveFact } from "../../fleet-data/details";
import { levelLabel, type PrinterError } from "../../fleet-data/errors";

const glyphs = {
  wifi: "M3 9a14 14 0 0 1 18 0M6.5 12.5a8.5 8.5 0 0 1 11 0M10 16a3 3 0 0 1 4 0M12 19h.01",
  doorClosed: "M3 21h18M6 21V4h12v17M14.5 13h.01",
  doorOpen: "M3 21h3m8 0h7M6 21V4h12v17M6 4l8-2v21l-8-2m4-8h.01",
  cloud: "M6 19a5 5 0 0 1-.8-9.93A7 7 0 0 1 18.6 8 5.5 5.5 0 0 1 18 19Z",
};

export function glyph(name: keyof typeof glyphs) {
  return svg`<svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24"
    fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d=${glyphs[name]}></path></svg>`;
}

function passive(fact: PassiveFact) {
  const icon = fact.kind === "wifi" ? "wifi" : fact.open ? "doorOpen" : "doorClosed";
  return html`<li aria-label=${fact.label} class=${`printers-card-fact${fact.warn ? " warn" : ""}`}>
    ${glyph(icon)}<span aria-hidden="true">${fact.text}</span>
  </li>`;
}

function message(error: PrinterError) {
  return html`<section class="printers-card-place-message ${error.level}" aria-label=${error.title}>
    <p><strong>${error.title}</strong> · ${levelLabel[error.level]}</p>
    <p>${error.detail}</p>
    ${error.said ? html`<p>${error.said}</p>` : nothing}
    ${
      error.code
        ? html`<p>${
            error.link
              ? html`<a class="external-link" href=${error.link} target="_blank" rel="noreferrer">${error.link_label ?? error.code}<span aria-hidden="true"> ↗</span></a>`
              : error.code
          }</p>`
        : nothing
    }
  </section>`;
}

type Facts = {
  details: Details;
  door: boolean;
  notices: readonly PrinterError[];
  warningsOnly: boolean;
  open: boolean;
  toggle: () => void;
};

export function cardFacts(view: Facts) {
  const all = facts(view.details, view.door, view.notices.length);
  const shown = view.warningsOnly
    ? all.filter((fact) => fact.kind === "notices" || (fact.kind === "door" && fact.open))
    : all;
  if (!shown.length) return nothing;
  return html`<ul class="facts printers-card-facts" aria-label="Printer facts">
    ${repeat(
      shown,
      (fact) => fact.kind,
      (fact) =>
        fact.kind !== "notices"
          ? passive(fact)
          : html`
      <li class="printers-card-notices">
        <button type="button" aria-label=${fact.label} aria-haspopup="dialog" aria-expanded=${view.open}
          data-notices-trigger @click=${view.toggle}>${fact.text}</button>
        ${
          view.open
            ? html`<div role="dialog" aria-label="Notices" tabindex="-1" class="printers-card-notices-panel"
          @keydown=${(event: KeyboardEvent) => {
            if (event.key === "Escape") {
              event.stopPropagation();
              view.toggle();
            }
          }}>
          <header><h3>Notices</h3><button type="button" aria-label="Close Notices" @click=${view.toggle}>×</button></header>
          ${view.notices.map(message)}
        </div>`
            : nothing
        }
      </li>`,
    )}
  </ul>`;
}

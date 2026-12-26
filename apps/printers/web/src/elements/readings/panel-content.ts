import { html, nothing } from "lit";
import { styleMap } from "lit/directives/style-map.js";
import { levelLabel, type PrinterError } from "../../fleet-data/errors";
import type { Row } from "../../fleet-data/panel-text";
import type { PanelView } from "./models";

export function panelValue({ value, unit, reading, savedTarget }: PanelView) {
  return html`
    <div>
      <p class="printers-readings-panel-numbers">
        <strong class="printers-readings-panel-number">${Math.round(value)}${unit}</strong>
        ${
          reading.target == null
            ? nothing
            : html`<span class="printers-readings-panel-arrow" aria-hidden="true">→</span>
                <span class="printers-readings-sr-only">target</span>
                <span class=${`printers-readings-panel-target ${reading.tone ?? ""}`}>${reading.target}°</span>`
        }
      </p>
      ${reading.caption ? html`<small class=${`printers-readings-panel-caption ${reading.tone ?? ""}`}>${reading.caption}</small>` : nothing}
    </div>
    ${savedTarget ? html`<p class="printers-readings-panel-caption">Target from Prusa Connect</p>` : nothing}
  `;
}

export function panelRows(rows: readonly Row[] | undefined) {
  if (!rows?.length) return nothing;
  return html`<dl class="printers-readings-panel-rows">${rows.map(
    (row) => html`<div class="printers-readings-panel-row">
        <dt class="printers-readings-panel-term">${row.name}</dt>
        <dd class="printers-readings-panel-data">
          <span class="printers-readings-panel-data-value">
            ${row.color ? html`<i class="printers-readings-panel-swatch" style=${styleMap({ background: row.color })} aria-hidden="true"></i>` : nothing}
            ${row.value}
          </span>
          ${row.detail ? html`<small class="printers-readings-panel-caption">${row.detail}</small>` : nothing}
        </dd>
      </div>`,
  )}</dl>`;
}

export function heaterMessage(error: PrinterError) {
  return html`
    <section class=${`printers-readings-fault-message ${error.level}`} aria-label=${error.title} data-message=${error.message}>
      <p class="printers-readings-fault-title">
        <i class="printers-readings-fault-dot" aria-hidden="true"></i>
        <strong class="printers-readings-fault-name">${error.title}</strong>
        <span class="printers-readings-fault-level">${levelLabel[error.level]}</span>
      </p>
      <p class="printers-readings-fault-copy">${error.detail}</p>
      ${error.said ? html`<p class="printers-readings-fault-copy">${error.said}</p>` : nothing}
      ${error.code ? html`<p class="printers-readings-fault-copy">${faultCode(error)}</p>` : nothing}
    </section>
  `;
}

function faultCode({ code, link, link_label }: PrinterError) {
  const reference = link && URL.canParse(link) ? new URL(link) : undefined;
  return reference?.protocol === "https:" || reference?.protocol === "http:"
    ? html`${link_label ? html`<span>${code}</span> · ` : nothing}
    <a class="external-link" href=${reference.href} target="_blank" rel="noreferrer">
      ${link_label ?? code}<span aria-hidden="true"> ↗</span><span class="printers-readings-sr-only"> (opens the maker's page)</span>
    </a>`
    : code;
}

export function monitoringNotice(detail: string, edit?: () => void) {
  return html`<div class="printers-readings-monitoring" role="note" aria-label="Monitoring only">
    <strong>Monitoring only</strong>
    <p class="printers-readings-fault-copy">${detail} Readings keep updating.</p>
    ${edit ? html`<button type="button" class="link" @click=${edit}>Open Edit printer</button>` : nothing}
  </div>`;
}

export function panelHeader(title: string, badge: string | undefined, close: () => void) {
  return html`<header class="printers-readings-panel-head">
    <h4 class="printers-readings-panel-title" title=${title}>${title}</h4>
    ${badge ? html`<span class="printers-readings-panel-badge"><i class="printers-readings-panel-badge-dot" aria-hidden="true"></i>${badge}</span>` : nothing}
    <button type="button" class="printers-readings-panel-close" aria-label="Close" @click=${close}>
      <svg class="printers-readings-line-icon" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" /></svg>
    </button>
  </header>`;
}

export function panelMore(title: string, content: unknown, toggle: (event: Event) => void) {
  return html`<details class="printers-readings-panel-more" @toggle=${toggle}>
    <summary class="printers-readings-panel-summary" role="button">
      ${title}
      <svg class="printers-readings-line-icon chevron" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><path d="M4 6l4 4 4-4" /></svg>
    </summary>
    <div class="printers-readings-panel-more-body">${content}</div>
  </details>`;
}

export function caption(text: string | undefined, tone: string | undefined, variant = "") {
  return text
    ? html`<small class=${`printers-readings-caption ${tone ?? ""}${variant}`} title=${text}>${text}</small>`
    : nothing;
}

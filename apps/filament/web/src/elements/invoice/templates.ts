import { html, type nothing, type TemplateResult } from "lit";
import { appHref } from "../../app-path";
import { mySpoolsAddress } from "../../data/remembered-search";
import { link } from "../../link";

type Content = string | TemplateResult | readonly TemplateResult[] | typeof nothing;

export function columns(main: TemplateResult, context: Content) {
  return html`<div class="filament-invoice-columns">
    <div class="filament-invoice-main">${main}</div>
    <div class="filament-invoice-context">${context}</div>
  </div>`;
}

export function card(title: string, body: Content) {
  return html`<section class="filament-invoice-card" aria-label=${title}><h2 class="filament-invoice-card-title">${title}</h2>${body}</section>`;
}

export function aside(title: string, body: Content) {
  return html`<aside class="filament-invoice-card" aria-label=${title}><h2 class="filament-invoice-card-title">${title}</h2>${body}</aside>`;
}

export function fields(entries: readonly (readonly [string, string | null])[]) {
  return html`<dl class="filament-invoice-fields">${entries.map(
    ([term, value]) => html`
    <div class="filament-invoice-field"><dt class="filament-invoice-term">${term}</dt><dd class="filament-invoice-value">${value ?? "—"}</dd></div>
  `,
  )}</dl>`;
}

export const twoDigits = (at: number) => String(at + 1).padStart(2, "0");

export function button(text: string, action: (() => void) | null, className = "pill secondary") {
  return html`<button type="button" class=${`filament-invoice-action ${className}`} ?disabled=${action === null} @click=${action}>${text}</button>`;
}

export function discard(label = "Cancel", className = "link-chip") {
  return link(mySpoolsAddress(), label, { className: `filament-invoice-action ${className}` });
}

export function settingsLink(text: string, destination: "filament" | "providers", className = "link-chip") {
  const path = destination === "filament" ? "/settings?category=filament" : "/settings#ai-providers";
  return html`<a class=${`filament-invoice-action ${className}`} href=${appHref(path)}>${text}</a>`;
}

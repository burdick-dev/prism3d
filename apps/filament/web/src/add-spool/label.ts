import { html } from "lit";
import { appHref } from "../app-path";
import type { NewCustom } from "../data/add-spools";
import { labelHref, SPOOL_SLOTS } from "../label-card";

type NewLabelOf = { color: string; like?: string | undefined } | { custom: NewCustom };

export function previewHref(of: NewLabelOf, grams: number | null, place: string | null = null): string {
  const query = new URLSearchParams();
  if ("custom" in of) query.set("custom", JSON.stringify(of.custom));
  else {
    query.set("color", of.color);
    if (of.like !== undefined) query.set("like", of.like);
  }
  if (grams !== null && Number.isFinite(grams)) query.set("grams", String(grams));
  if (place) query.set("place", place);
  return appHref(`/api/filament/labels/new/spool.png?${query}`);
}

export function newLabel(of: NewLabelOf, grams: number | null, place: string | null) {
  return html`<section class="filament-add-spool-card" aria-label="Label">
    <h2 class="filament-add-spool-title">Label</h2>
    <img class="filament-add-spool-label-preview" src=${previewHref(of, grams, place)} alt="Label preview">
    <p class="filament-add-spool-hint">40 × 30 mm · Nozzle, Bed, Dry, Chamber. Change the layout on the spool page.</p>
  </section>`;
}

export const spoolLabel = (code: string) => labelHref({ spool: code }, "png", "hex", SPOOL_SLOTS);

/** The tab must open while the click still counts as a user gesture. */
export const labelTab = (print: boolean): Window | null => (print ? window.open("", "_blank") : null);

/** Close the placeholder on a refused or superseded action. */
export function showLabel(tab: Window | null, code?: string) {
  if (!tab) return;
  if (code === undefined) return tab.close();
  tab.location.href = spoolLabel(code);
}

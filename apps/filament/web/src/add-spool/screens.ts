import { html, nothing } from "lit";
import type { Color, Filament } from "../data/catalog";
import { placementReviewOf } from "../data/placement-review";
import { slotOnly, slotPath, slotPercent, withFrom } from "../data/printer-slot";
import { catalogAddress } from "../data/remembered-search";
import { slotName, tagOfParams, type UntaggedSpool } from "../data/rfid-tags";
import type { Values } from "../data/spool-details";
import { link } from "../link";
import { banner } from "../ui";
import { likeForm, type Start } from "./custom-form";
import { blank, type Form, fromSlot } from "./form";
import { notInCatalog } from "./not-in-catalog";
import type { AddReads, AddSource } from "./reads";
import { chosenColor, slotWhere, unmatched } from "./slot";

export type CatalogForm = {
  kind: "catalog";
  key: string;
  initial: Form;
  filament: Filament;
  color: Color;
  slot?: {
    change: string;
    place: string;
    description: string;
    where: string;
    placed: string | undefined;
    untagged: UntaggedSpool[] | null;
    error: string | null;
  };
};

export type CustomForm = { kind: "custom"; key: string; initial: Form; values: Values; source: string; start: Start };
export type FormScreen = CatalogForm | CustomForm;

const back = (href: string, name: string) => link(href, `← ${name}`, { className: "filament-add-spool-back" });
export const catalogBack = () => back(catalogAddress(), "Catalog");
export const printerBack = () => back("/", "Printers");
const spoolBack = (code: string) => back(`/filament/spools/${code}`, `Spool ${code}`);
const loading = html`<p class="quiet" role="status" aria-label="Loading spool form">Loading…</p>`;

export function catalogForm(source: AddSource, reads: AddReads, reviewed: FormScreen | null): CatalogForm | null {
  if (reviewed?.kind === "catalog" && reviewed.slot) {
    return { ...reviewed, slot: { ...reviewed.slot, ...untagged(reads) } };
  }
  const base = catalogSelection(source, reads);
  if (!base) return null;
  if (source.kind === "slot") return printerForm(base, source.params, reads);
  return source.kind === "like" ? copyForm(base, reads) : base;
}

function catalogSelection(source: AddSource, reads: AddReads): CatalogForm | null {
  const filament = reads.filament.data.value?.filament;
  if (!filament) return null;
  const id = colorId(source, reads);
  const color = filament.colors.find((each) => each.id === id);
  return color ? { kind: "catalog", key: color.id, filament, color, initial: blank(color) } : null;
}

function copyForm(base: CatalogForm, reads: AddReads): CatalogForm | null {
  const spool = reads.spool.data.value;
  const loaded = reads.values.data.value;
  if (!spool || !loaded?.ok) return null;
  return { ...base, initial: { ...likeForm(loaded.value, spool), like: spool.code } };
}

function colorId({ kind, params }: AddSource, reads: AddReads) {
  if (kind === "catalog") return params.get("color");
  if (kind === "like") return reads.spool.data.value?.color?.id ?? null;
  const slot = reads.slot.data.value;
  if (!slot || slot.spool || !tagOfParams(params)) return null;
  return (chosenColor(params) ?? slot.color)?.color_id ?? null;
}

function printerForm(base: CatalogForm, params: URLSearchParams, reads: AddReads): CatalogForm | null {
  const { value: slot, error } = reads.slot.data;
  const tag = tagOfParams(params);
  if (!slot || !tag || error) return null;
  const position = slotWhere(slot, params);
  const name = slot.place?.name ?? null;
  return {
    ...base,
    initial: {
      ...fromSlot(base.color, tag, slot.place, slotPercent(params)),
      placementReview: placementReviewOf(slot.placement_review),
    },
    slot: {
      change: withFrom(`/filament/catalog/${encodeURIComponent(base.filament.id)}`, slotOnly(params)),
      place: [name, position].filter(Boolean).join(" › "),
      description: [position, name].filter(Boolean).join(" on "),
      where: slot.place ? slotName(slot.place.name, slot.place.position) : slotPath(params),
      placed: slot.placed?.code,
      ...untagged(reads),
    },
  };
}

function untagged(reads: AddReads) {
  const { value, error } = reads.untagged.data;
  return { untagged: value, error };
}

export function catalogHeader(source: AddSource) {
  if (source.kind === "slot") return printerBack();
  if (source.kind === "like") return spoolBack(source.params.get("like") ?? "");
  return catalogBack();
}

export function catalogWait(source: AddSource, reads: AddReads) {
  return html`${catalogHeader(source)}${waiting(source, reads)}`;
}

function waiting(source: AddSource, reads: AddReads) {
  const failed = readsError(source, reads);
  if (failed !== nothing) return failed;
  if (source.kind === "like") {
    return reads.spoolFailed || noColor(source, reads)
      ? banner("That spool or its color is no longer there to copy.", "copy-missing")
      : loading;
  }
  if (source.kind === "slot") {
    const slot = reads.slot.data.value;
    if (!slot) return loading;
    const matched = chosenColor(source.params) ?? slot.color;
    if (!matched || slot.spool || !tagOfParams(source.params) || noColor(source, reads))
      return unmatched(slot, source.params);
    return loading;
  }
  if (!noColor(source, reads) && source.params.get("filament")) return loading;
  return html`<div class="empty">
    <h1 tabindex="-1">Color not found</h1>
    <p>The catalog has no such color. Choose one from a filament's page.</p>
    ${notInCatalog()}
  </div>`;
}

function noColor(source: AddSource, reads: AddReads) {
  const filament = reads.filament.data.value?.filament;
  return (
    reads.filament.missing ||
    (filament !== undefined && !filament.colors.some((color) => color.id === colorId(source, reads)))
  );
}

export function readsError(source: AddSource, reads: AddReads) {
  const error = reads.filament.data.error ?? reads.slot.data.error ?? reads.spool.data.error ?? reads.values.data.error;
  return error ? banner(error, `${source.kind}-unread`) : nothing;
}

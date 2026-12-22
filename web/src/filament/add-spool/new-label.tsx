import { appHref } from "../../app-path";
import { Button } from "../../ui";
import type { NewCustom } from "../data/add-spools";
import { labelHref, SPOOL_SLOTS } from "../label-card";
import "../label-card.css";

/** What the new spool's label is of: a catalog color, kept like a spool's, or a custom spool. */
export type NewLabelOf = { color: string; like?: string | undefined } | { custom: NewCustom };

/**
 * The address of the label a spool will get, before it is added, starting with `grams`, in the
 * place with id `place`, which becomes its home when it is a shelf or cabinet.
 */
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

/**
 * Label (Figma 158:2582, 298:2778): the library label the spool will get, drawn by the filament
 * service as the spool page's Library label is, in that card's layout.
 */
export function NewLabel({ of, grams, place }: { of: NewLabelOf; grams: number | null; place: string | null }) {
  return (
    <section className="add-card new-label" aria-labelledby="new-label-title">
      <h2 id="new-label-title">Label</h2>
      <img className="label-preview" src={previewHref(of, grams, place)} alt="Label preview" />
      <p className="hint">40 × 30 mm · Nozzle, Bed, Dry, Chamber. Change the layout on the spool page.</p>
    </section>
  );
}

/** Save and print label, then Save; `onPrint` saves and opens the label. */
export function SaveButtons({
  saving,
  held = false,
  onPrint,
}: {
  saving: boolean;
  held?: boolean;
  onPrint: () => void;
}) {
  return (
    <>
      <Button type="button" disabled={saving || held} onClick={onPrint}>
        {saving ? "Saving…" : "Save and print label"}
      </Button>
      <Button type="submit" variant="secondary" disabled={saving || held}>
        Save
      </Button>
    </>
  );
}

/**
 * A tab for the label, opened while the click that asks for it still counts, so the browser lets
 * it open; null when the label is not wanted.
 */
export const labelTab = (print: boolean): Window | null => (print ? window.open("", "_blank") : null);

/**
 * Shows spool `code`'s label in `tab`, as the spool page's View opens it, or closes the tab when
 * nothing was added.
 */
export function showLabel(tab: Window | null, code: string | undefined) {
  if (!tab) return;
  if (code === undefined) return tab.close();
  tab.location.href = labelHref({ spool: code }, "png", "hex", SPOOL_SLOTS);
}

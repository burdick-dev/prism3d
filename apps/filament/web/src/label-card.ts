import { appHref } from "./app-path";
import { publication } from "./publication";

export type LabelFormat = "png" | "svg" | "pdf";
export type LabelRgb = "hex" | "rgb" | "none";
export type LabelOf = { spool: string } | { color: string };

/** A library label's slots until others are chosen. */
export const SPOOL_SLOTS = ["nozzle", "bed", "dry", "chamber"];

/** The service renders the same template in each file type (ADR 0017). */
export function labelHref(
  of: LabelOf,
  format: LabelFormat,
  rgb: LabelRgb,
  slots: readonly string[],
  download = false,
): string {
  const path = "spool" in of ? `spools/${of.spool}` : `colors/${encodeURIComponent(of.color)}`;
  const query = new URLSearchParams({ rgb });
  for (const [index, slot] of slots.entries()) query.set(`slot${index + 1}`, slot);
  if (download) query.set("download", "");
  return appHref(`/api/filament/labels/${path}.${format}?${query}`);
}

/** Use the public operation so headings need not know the card's control IDs. */
export function focusLabelCard(host: ParentNode) {
  const card = host.querySelector("filament-label-card");
  if (card && "focusChoices" in card && typeof card.focusChoices === "function") card.focusChoices();
}

export function labelCard(of: LabelOf, revision = 0) {
  return publication("filament-label-card", (node) => {
    Object.assign(node, { of, revision });
  });
}
